param(
    [Parameter(Mandatory)][ValidateSet('Install', 'Stop', 'Uninstall')][string]$Operation,
    [Parameter(Mandatory)][string]$InstallDirectory
)

$ErrorActionPreference = 'Stop'
$directory = [IO.Path]::GetFullPath($InstallDirectory).TrimEnd('\')
$daemonExe = Join-Path $directory 'oryc-daemon.exe'
$cliExe = Join-Path $directory 'oryc.exe'
$runSubkey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$runValueName = 'Oryc Daemon'
$expectedCommand = "`"$daemonExe`""

function Stop-OrycDaemon {
    if (Test-Path -LiteralPath $cliExe -PathType Leaf) {
        try {
            & $cliExe daemon stop *> $null
        } catch {}
    }
    $procs = Get-Process -Name 'oryc-daemon' -ErrorAction SilentlyContinue
    foreach ($proc in $procs) {
        try {
            $path = $proc.Path
            if (-not $path -or $path -ieq $daemonExe) {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            }
        } catch {}
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ([DateTime]::UtcNow -lt $deadline) {
        $remaining = Get-Process -Name 'oryc-daemon' -ErrorAction SilentlyContinue |
            Where-Object { -not $_.Path -or $_.Path -ieq $daemonExe }
        if (-not $remaining) { break }
        Start-Sleep -Milliseconds 100
    }
}

if ($Operation -eq 'Stop') {
    Stop-OrycDaemon
    return
}

$user = [Microsoft.Win32.Registry]::CurrentUser
$runKey = $user.CreateSubKey($runSubkey)
try {
    if ($Operation -eq 'Install') {
        $runKey.SetValue($runValueName, $expectedCommand, [Microsoft.Win32.RegistryValueKind]::String)
        if (Test-Path -LiteralPath $daemonExe -PathType Leaf) {
            Start-Process -FilePath $daemonExe -WindowStyle Hidden
        }
    } elseif ($Operation -eq 'Uninstall') {
        Stop-OrycDaemon
        $existing = $runKey.GetValue($runValueName, $null)
        if ($existing -ieq $expectedCommand) {
            $runKey.DeleteValue($runValueName, $false)
        }
    }
} finally {
    $runKey.Dispose()
}
