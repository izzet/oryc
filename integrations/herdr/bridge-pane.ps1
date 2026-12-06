$ErrorActionPreference = 'Stop'

$pluginRoot = $PSScriptRoot
$remoteClientPath = Join-Path $pluginRoot 'oryc-remote.py'

function Resolve-OrycLauncher {
    $cmd = Get-Command oryc.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty Source
    if ($cmd) { return $cmd }

    $installed = Join-Path $env:LOCALAPPDATA 'Oryc\oryc.exe'
    if (Test-Path -LiteralPath $installed -PathType Leaf) { return $installed }

    $repoRoot = Split-Path -Parent (Split-Path -Parent $pluginRoot)
    foreach ($profile in @('debug', 'release')) {
        $devExe = Join-Path $repoRoot "target\$profile\oryc.exe"
        if (Test-Path -LiteralPath $devExe -PathType Leaf) { return $devExe }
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

function Start-LocalBridge($orycExe, $alias, $infoFile) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $orycExe
    $psi.Arguments = "bridge --host `"$alias`" --port 0 --info-file `"$infoFile`""
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    $proc.EnableRaisingEvents = $true
    $null = $proc.add_OutputDataReceived({
        param($sender, $e)
        if ($e.Data) { [Console]::Out.WriteLine("[$alias] $($e.Data)") }
    })
    $null = $proc.add_ErrorDataReceived({
        param($sender, $e)
        if ($e.Data) { [Console]::Out.WriteLine("[$alias] $($e.Data)") }
    })
    if (-not $proc.Start()) {
        throw "Failed to start local bridge for $alias"
    }
    $proc.BeginOutputReadLine()
    $proc.BeginErrorReadLine()

    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ($proc.HasExited) {
            throw "Local bridge for $alias exited prematurely with code $($proc.ExitCode)"
        }
        if (Test-Path -LiteralPath $infoFile -PathType Leaf) {
            $content = Get-Content -LiteralPath $infoFile -Raw -ErrorAction SilentlyContinue
            if ($content) {
                $info = $content | ConvertFrom-Json
                return [pscustomobject]@{
                    Process = $proc
                    Port = [int]$info.port
                    Token = [string]$info.token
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
        $installPsi.Arguments = "-T -o BatchMode=yes -o ConnectTimeout=10 $sshTarget `"umask 077 && mkdir -p ~/.local/bin && if [ ! -e ~/.local/bin/oryc ] || grep -q 'remote bridge client' ~/.local/bin/oryc 2>/dev/null; then cat > ~/.local/bin/oryc && chmod 700 ~/.local/bin/oryc; else cat >/dev/null; fi`""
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

function Start-SshTunnel($sshTarget, $localPort) {
    $state = [hashtable]::Synchronized(@{ RemotePort = $null; LastError = '' })
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = 'ssh.exe'
    $psi.Arguments = "-N -T -o BatchMode=yes -o ExitOnForwardFailure=yes -o LogLevel=INFO -o ServerAliveInterval=30 -o ServerAliveCountMax=3 -R 127.0.0.1:0:127.0.0.1:$localPort $sshTarget"
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    $proc.EnableRaisingEvents = $true
    $null = $proc.add_ErrorDataReceived({
        param($sender, $e)
        if (-not $e.Data) { return }
        if ($e.Data -match 'Allocated port (\d+) for remote forward') {
            $state.RemotePort = [int]$Matches[1]
        } else {
            $state.LastError = $e.Data
        }
    })
    if (-not $proc.Start()) {
        throw "Failed to launch ssh.exe for $sshTarget"
    }
    $proc.BeginOutputReadLine()
    $proc.BeginErrorReadLine()

    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ($proc.HasExited) {
            throw "SSH tunnel for $sshTarget exited ($($proc.ExitCode)): $($state.LastError)"
        }
        if ($state.RemotePort) {
            return [pscustomobject]@{
                Process = $proc
                RemotePort = [int]$state.RemotePort
            }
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
        $infoFile = Join-Path $tempDir ("$($target.Alias -replace '[^A-Za-z0-9_-]', '_').json")
        $bridge = Start-LocalBridge -orycExe $orycExe -alias $target.Alias -infoFile $infoFile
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
            if ($session.Bridge.Process.HasExited) {
                Write-Host "[oryc-bridge] Local bridge for $($session.Target.Alias) exited; restarting..."
                $infoFile = Join-Path $tempDir ("$($session.Target.Alias -replace '[^A-Za-z0-9_-]', '_').json")
                $session.Bridge = Start-LocalBridge -orycExe $orycExe -alias $session.Target.Alias -infoFile $infoFile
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
                    $tunnel = Start-SshTunnel -sshTarget $session.Target.SshTarget -localPort $session.Bridge.Port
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
        Start-Sleep -Seconds 1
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
