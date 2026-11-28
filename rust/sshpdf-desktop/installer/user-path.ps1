param(
    [Parameter(Mandatory)][ValidateSet('Add', 'Remove')][string]$Operation,
    [Parameter(Mandatory)][string]$InstallDirectory
)

$ErrorActionPreference = 'Stop'
$directory = [IO.Path]::GetFullPath($InstallDirectory).TrimEnd('\')
if ($directory.Contains(';')) {
    throw 'An install directory containing a semicolon cannot be added to PATH.'
}

$user = [Microsoft.Win32.Registry]::CurrentUser
$environment = $user.CreateSubKey('Environment')
$ownership = $user.CreateSubKey('Software\SSHPDF\Installer\PathEntries')
$rawOption = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames

try {
    $rawPath = $environment.GetValue('Path', $null, $rawOption)
    $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
    if ($null -ne $rawPath) {
        $kind = $environment.GetValueKind('Path')
        if ($kind -notin @('String', 'ExpandString')) {
            throw "Unexpected user PATH registry type: $kind"
        }
    }
    $ownedEntry = $ownership.GetValue($directory)
    $entries = [System.Collections.Generic.List[string]]::new()
    if ($null -ne $rawPath) {
        $entries.AddRange($rawPath.Split(';'))
    }

    if ($Operation -eq 'Add') {
        foreach ($entry in $entries) {
            $candidate = $entry.Trim().Trim('"')
            if ($kind -eq 'ExpandString') {
                $candidate = [Environment]::ExpandEnvironmentVariables($candidate)
            }
            if ($candidate.Replace('/', '\').TrimEnd('\') -ieq $directory) {
                return
            }
        }

        # Record ownership before editing PATH so setup can be retried after a write failure.
        $ownership.SetValue($directory, $directory)
        if ($rawPath) {
            $environment.SetValue('Path', "$rawPath;$directory", $kind)
        } else {
            $environment.SetValue('Path', $directory, $kind)
        }
    } elseif ($null -ne $ownedEntry) {
        $index = $entries.LastIndexOf($ownedEntry)
        if ($index -ge 0) {
            $entries.RemoveAt($index)
            if ($entries.Count -eq 0) {
                $environment.DeleteValue('Path', $false)
            } else {
                $environment.SetValue('Path', ($entries -join ';'), $kind)
            }
        }
        $ownership.DeleteValue($directory, $false)
    }
} finally {
    $ownership.Dispose()
    $environment.Dispose()
}
