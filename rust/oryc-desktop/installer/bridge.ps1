param(
    [Parameter(Mandatory)][ValidateSet('Install', 'Stop', 'Uninstall')][string]$Operation,
    [Parameter(Mandatory)][string]$InstallDirectory
)

$ErrorActionPreference = 'Stop'
$directory = [IO.Path]::GetFullPath($InstallDirectory).TrimEnd('\')
$bridgeExe = Join-Path $directory 'oryc-bridge.exe'
$cliExe = Join-Path $directory 'oryc.exe'
$runSubkey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$runValueName = 'Oryc Bridge'
$expectedCommand = "`"$bridgeExe`""

function Stop-OrycBridge {
    if (Test-Path -LiteralPath $cliExe -PathType Leaf) {
        try {
            & $cliExe bridge stop *> $null
        } catch {}
    }
    $procs = Get-Process -Name 'oryc-bridge' -ErrorAction SilentlyContinue
    foreach ($proc in $procs) {
        try {
            $path = $proc.Path
            if (-not $path -or $path -ieq $bridgeExe) {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            }
        } catch {}
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ([DateTime]::UtcNow -lt $deadline) {
        $remaining = Get-Process -Name 'oryc-bridge' -ErrorAction SilentlyContinue |
            Where-Object { -not $_.Path -or $_.Path -ieq $bridgeExe }
        if (-not $remaining) { break }
        Start-Sleep -Milliseconds 100
    }
}

if ($Operation -eq 'Stop') {
    Stop-OrycBridge
    return
}

$user = [Microsoft.Win32.Registry]::CurrentUser
$runKey = $user.CreateSubKey($runSubkey)
try {
    if ($Operation -eq 'Install') {
        $runKey.SetValue($runValueName, $expectedCommand, [Microsoft.Win32.RegistryValueKind]::String)
        if (Test-Path -LiteralPath $bridgeExe -PathType Leaf) {
            Start-Process -FilePath $bridgeExe -WindowStyle Hidden
        }
    } elseif ($Operation -eq 'Uninstall') {
        Stop-OrycBridge
        $existing = $runKey.GetValue($runValueName, $null)
        if ($existing -ieq $expectedCommand) {
            $runKey.DeleteValue($runValueName, $false)
        }
    }
} finally {
    $runKey.Dispose()
}
