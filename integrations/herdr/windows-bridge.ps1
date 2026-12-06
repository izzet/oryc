$ErrorActionPreference = 'Stop'

$pluginRoot = $PSScriptRoot
$remoteClientPath = Join-Path $pluginRoot 'oryc-client.py'

function Test-BridgeSupport($exePath) {
    if (-not $exePath -or -not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        return $false
    }
    try {
        & $exePath bridge --help *> $null
        return ($LASTEXITCODE -eq 0)
    } catch {
        return $false
    }
}

function Resolve-OrycLauncher {
    if ($env:ORYC_CLI_PATH -and (Test-BridgeSupport $env:ORYC_CLI_PATH)) {
        return $env:ORYC_CLI_PATH
    }

    $candidates = New-Object System.Collections.Generic.List[string]
    $cmd = Get-Command oryc.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty Source
    if ($cmd) { $candidates.Add($cmd) }

    $installed = Join-Path $env:LOCALAPPDATA 'Oryc\oryc.exe'
    if ($installed -and ($candidates -notcontains $installed)) { $candidates.Add($installed) }

    $repoRoot = Split-Path -Parent (Split-Path -Parent $pluginRoot)
    foreach ($profile in @('release', 'debug')) {
        $devExe = Join-Path $repoRoot "target\$profile\oryc.exe"
        if ($candidates -notcontains $devExe) { $candidates.Add($devExe) }
    }

    foreach ($candidate in $candidates) {
        if (Test-BridgeSupport $candidate) {
            return $candidate
        }
    }

    if ($cmd -or (Test-Path -LiteralPath $installed -PathType Leaf)) {
        throw 'Installed oryc.exe does not support "oryc bridge". Upgrade Oryc on this Windows machine.'
    }
    throw 'Install Oryc on this Windows machine or add oryc.exe to PATH.'
}

function Get-BridgeTargets {
    $targets = New-Object System.Collections.Generic.List[object]
    $seen = @{}

    if ($env:ORYC_BRIDGE_HOSTS) {
        foreach ($item in $env:ORYC_BRIDGE_HOSTS.Split(',')) {
            $alias = $item.Trim()
            if ($alias -and -not $seen.ContainsKey($alias)) {
                $seen[$alias] = $true
                $targets.Add([pscustomobject]@{ Alias = $alias; SshTarget = $alias; Label = $alias })
            }
        }
    }

    if ($env:HERDR_PLUGIN_CONFIG_DIR) {
        $hostsFile = Join-Path $env:HERDR_PLUGIN_CONFIG_DIR 'hosts.txt'
        if (Test-Path -LiteralPath $hostsFile -PathType Leaf) {
            foreach ($line in Get-Content -LiteralPath $hostsFile) {
                $trimmed = $line.Trim()
                if (-not $trimmed -or $trimmed.StartsWith('#')) { continue }
                if (-not $seen.ContainsKey($trimmed)) {
                    $seen[$trimmed] = $true
                    $targets.Add([pscustomobject]@{ Alias = $trimmed; SshTarget = $trimmed; Label = $trimmed })
                }
            }
        }
    }

    $herdr = if ($env:HERDR_BIN_PATH) { $env:HERDR_BIN_PATH } else { 'herdr' }
    try {
        $raw = & $herdr machine list --json 2>$null
        if ($LASTEXITCODE -eq 0 -and $raw) {
            $machines = $raw | ConvertFrom-Json
            foreach ($machine in $machines) {
                if (-not $machine.enabled) { continue }
                $sshTarget = [string]$machine.target
                if ($sshTarget -match '[\s"''`$&|;<>]') {
                    Write-Host "[oryc-bridge] Skipping unsafe target '$sshTarget'"
                    continue
                }
                $alias = if ($sshTarget -match '^ssh://(?:[^@]+@)?([^:/]+)') { $Matches[1] } else { $sshTarget }
                if ($alias -notmatch '^[A-Za-z0-9_.@][A-Za-z0-9_.@-]*$') {
                    Write-Host "[oryc-bridge] Skipping unsupported target '$sshTarget'"
                    continue
                }
                if (-not $seen.ContainsKey($alias)) {
                    $seen[$alias] = $true
                    $targets.Add([pscustomobject]@{
                        Alias = $alias
                        SshTarget = $sshTarget
                        Label = [string]$machine.label
                    })
                }
            }
        }
    } catch {
        Write-Host "[oryc-bridge] Could not query herdr machines: $($_.Exception.Message)"
    }

    return $targets
}

function Read-LogTail($path, [ref]$offset) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        return @()
    }
    try {
        $fs = [System.IO.File]::Open($path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        try {
            if ($fs.Length -le $offset.Value) {
                return @()
            }
            $null = $fs.Seek($offset.Value, [System.IO.SeekOrigin]::Begin)
            $sr = [System.IO.StreamReader]::new($fs, [System.Text.Encoding]::UTF8, $true)
            $text = $sr.ReadToEnd()
            $offset.Value = $fs.Position
            if (-not $text) { return @() }
            return ($text -split "`r?`n") | Where-Object { $_ -ne '' }
        } finally {
            $fs.Dispose()
        }
    } catch {
        return @()
    }
}

function Start-LocalBridge($orycExe, $alias, $workDir) {
    $safe = $alias -replace '[^A-Za-z0-9_-]', '_'
    $infoFile = Join-Path $workDir "$safe.info.json"
    $outFile = Join-Path $workDir "$safe.bridge.out.log"
    $errFile = Join-Path $workDir "$safe.bridge.err.log"
    Remove-Item -LiteralPath $infoFile, $outFile, $errFile -Force -ErrorAction SilentlyContinue

    $proc = Start-Process -FilePath $orycExe `
        -ArgumentList @('bridge', '--host', $alias, '--port', '0', '--info-file', "`"$infoFile`"") `
        -RedirectStandardOutput $outFile `
        -RedirectStandardError $errFile `
        -NoNewWindow -PassThru

    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ($proc.HasExited) {
            $errText = Get-Content -LiteralPath $errFile -Raw -ErrorAction SilentlyContinue
            throw "Local bridge for $alias exited prematurely ($($proc.ExitCode)): $errText"
        }
        if (Test-Path -LiteralPath $infoFile -PathType Leaf) {
            $content = Get-Content -LiteralPath $infoFile -Raw -ErrorAction SilentlyContinue
            if ($content) {
                $info = $content | ConvertFrom-Json
                return [pscustomobject]@{
                    Process = $proc
                    Port = [int]$info.port
                    Token = [string]$info.token
                    ErrFile = $errFile
                    ErrOffset = 0L
                }
            }
        }
        Start-Sleep -Milliseconds 50
    }
    try { $proc.Kill() } catch {}
    throw "Timed out waiting for local bridge info for $alias"
}

function Install-RemoteBridgeFiles($sshTarget, $remotePort, $token) {
    $bridgeJson = (@{
        addr = "127.0.0.1:$remotePort"
        token = $token
    } | ConvertTo-Json -Compress) + "`n"

    $cfgProc = [System.Diagnostics.ProcessStartInfo]::new()
    $cfgProc.FileName = 'ssh.exe'
    $cfgProc.Arguments = "-T -o BatchMode=yes -o ConnectTimeout=10 $sshTarget `"umask 077 && mkdir -p ~/.config/oryc && cat > ~/.config/oryc/bridge.json`""
    $cfgProc.UseShellExecute = $false
    $cfgProc.CreateNoWindow = $true
    $cfgProc.RedirectStandardInput = $true
    $cfgProc.RedirectStandardError = $true
    $p = [System.Diagnostics.Process]::Start($cfgProc)
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)
    $bytes = $utf8NoBom.GetBytes($bridgeJson)
    $p.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $p.StandardInput.Close()
    $err = $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    if ($p.ExitCode -ne 0) {
        throw "Failed to write remote ~/.config/oryc/bridge.json on ${sshTarget}: $err"
    }

    if (Test-Path -LiteralPath $remoteClientPath -PathType Leaf) {
        $scriptBody = ((Get-Content -LiteralPath $remoteClientPath -Raw) -replace "`r`n", "`n")
        $installPsi = [System.Diagnostics.ProcessStartInfo]::new()
        $installPsi.FileName = 'ssh.exe'
        $installPsi.Arguments = "-T -o BatchMode=yes -o ConnectTimeout=10 $sshTarget `"umask 077 && mkdir -p ~/.local/bin && if [ ! -e ~/.local/bin/oryc ] || grep -q 'remote JSON bridge\|loopback JSON bridge' ~/.local/bin/oryc 2>/dev/null; then cat > ~/.local/bin/oryc && chmod 700 ~/.local/bin/oryc; else cat >/dev/null; fi`""
        $installPsi.UseShellExecute = $false
        $installPsi.CreateNoWindow = $true
        $installPsi.RedirectStandardInput = $true
        $installPsi.RedirectStandardError = $true
        $ip = [System.Diagnostics.Process]::Start($installPsi)
        $sBytes = $utf8NoBom.GetBytes($scriptBody)
        $ip.StandardInput.BaseStream.Write($sBytes, 0, $sBytes.Length)
        $ip.StandardInput.Close()
        $iErr = $ip.StandardError.ReadToEnd()
        $ip.WaitForExit()
        if ($ip.ExitCode -ne 0) {
            Write-Host "[oryc-bridge] Note: could not install ~/.local/bin/oryc on ${sshTarget}: $iErr"
        }
    }
}

function Start-SshTunnel($sshTarget, $localPort, $workDir) {
    $safe = $sshTarget -replace '[^A-Za-z0-9_-]', '_'
    $outFile = Join-Path $workDir "$safe.ssh.out.log"
    $errFile = Join-Path $workDir "$safe.ssh.err.log"
    Remove-Item -LiteralPath $outFile, $errFile -Force -ErrorAction SilentlyContinue

    $sshArgs = @(
        '-N', '-T',
        '-o', 'BatchMode=yes',
        '-o', 'ExitOnForwardFailure=yes',
        '-o', 'LogLevel=INFO',
        '-o', 'ServerAliveInterval=30',
        '-o', 'ServerAliveCountMax=3',
        '-R', "127.0.0.1:0:127.0.0.1:$localPort",
        $sshTarget
    )
    $proc = Start-Process -FilePath 'ssh.exe' `
        -ArgumentList $sshArgs `
        -RedirectStandardOutput $outFile `
        -RedirectStandardError $errFile `
        -NoNewWindow -PassThru

    $offset = 0L
    $lastError = ''
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while ([DateTime]::UtcNow -lt $deadline) {
        foreach ($line in (Read-LogTail $errFile ([ref]$offset))) {
            if ($line -match 'Allocated port (\d+) for remote forward') {
                return [pscustomobject]@{
                    Process = $proc
                    RemotePort = [int]$Matches[1]
                    ErrFile = $errFile
                    ErrOffset = $offset
                }
            }
            $lastError = $line
        }
        if ($proc.HasExited) {
            throw "SSH tunnel for $sshTarget exited ($($proc.ExitCode)): $lastError"
        }
        Start-Sleep -Milliseconds 100
    }
    try { $proc.Kill() } catch {}
    throw "Timed out waiting for SSH reverse-forward port allocation on $sshTarget"
}

$orycExe = Resolve-OrycLauncher
Write-Host "[oryc-bridge] Using launcher: $orycExe"

$targets = Get-BridgeTargets
if (-not $targets -or $targets.Count -eq 0) {
    Write-Host '[oryc-bridge] No enabled remote targets found.'
    Write-Host '[oryc-bridge] Add a machine with `herdr machine add <alias>` or list SSH aliases in:'
    if ($env:HERDR_PLUGIN_CONFIG_DIR) {
        Write-Host "  $(Join-Path $env:HERDR_PLUGIN_CONFIG_DIR 'hosts.txt')"
    }
    Write-Host '[oryc-bridge] Press Ctrl+C or close this tab to exit.'
    while ($true) { Start-Sleep -Seconds 5 }
}

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("oryc-bridge-" + [System.Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $tempDir -Force

$sessions = New-Object System.Collections.Generic.List[object]

try {
    foreach ($target in $targets) {
        $bridge = Start-LocalBridge -orycExe $orycExe -alias $target.Alias -workDir $tempDir
        $sessions.Add([pscustomobject]@{
            Target = $target
            Bridge = $bridge
            Tunnel = $null
            NextRetry = [DateTime]::UtcNow
        })
        Write-Host "[oryc-bridge] Local loopback bridge ready for $($target.Alias) on 127.0.0.1:$($bridge.Port)"
    }

    Write-Host '[oryc-bridge] Keeping SSH reverse tunnels active. Close this pane or press Ctrl+C to stop.'
    while ($true) {
        foreach ($session in $sessions) {
            $errOff = $session.Bridge.ErrOffset
            foreach ($line in (Read-LogTail $session.Bridge.ErrFile ([ref]$errOff))) {
                Write-Host "[$($session.Target.Alias)] $line"
            }
            $session.Bridge.ErrOffset = $errOff

            if ($session.Bridge.Process.HasExited) {
                Write-Host "[oryc-bridge] Local bridge for $($session.Target.Alias) exited; restarting..."
                $session.Bridge = Start-LocalBridge -orycExe $orycExe -alias $session.Target.Alias -workDir $tempDir
                if ($session.Tunnel -and -not $session.Tunnel.Process.HasExited) {
                    try { $session.Tunnel.Process.Kill() } catch {}
                }
                $session.Tunnel = $null
                $session.NextRetry = [DateTime]::UtcNow
            }

            $needsConnect = (-not $session.Tunnel) -or $session.Tunnel.Process.HasExited
            if ($needsConnect -and [DateTime]::UtcNow -ge $session.NextRetry) {
                try {
                    Write-Host "[oryc-bridge] Connecting reverse tunnel to $($session.Target.SshTarget)..."
                    $tunnel = Start-SshTunnel -sshTarget $session.Target.SshTarget -localPort $session.Bridge.Port -workDir $tempDir
                    Install-RemoteBridgeFiles -sshTarget $session.Target.SshTarget -remotePort $tunnel.RemotePort -token $session.Bridge.Token
                    $session.Tunnel = $tunnel
                    Write-Host "[oryc-bridge] Connected $($session.Target.Alias) (remote 127.0.0.1:$($tunnel.RemotePort) -> local 127.0.0.1:$($session.Bridge.Port))"
                } catch {
                    Write-Host "[oryc-bridge] $($session.Target.Alias): $($_.Exception.Message)"
                    $session.Tunnel = $null
                    $session.NextRetry = [DateTime]::UtcNow.AddSeconds(10)
                }
            }
        }
        Start-Sleep -Milliseconds 500
    }
} finally {
    foreach ($session in $sessions) {
        if ($session.Tunnel -and $session.Tunnel.Process -and -not $session.Tunnel.Process.HasExited) {
            try { $session.Tunnel.Process.Kill() } catch {}
        }
        if ($session.Bridge -and $session.Bridge.Process -and -not $session.Bridge.Process.HasExited) {
            try { $session.Bridge.Process.Kill() } catch {}
        }
    }
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
