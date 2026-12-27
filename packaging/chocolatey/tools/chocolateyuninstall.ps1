$ErrorActionPreference = 'Stop'

[array]$keys = Get-UninstallRegistryKey -SoftwareName 'Oryc'
if ($keys.Count -eq 0) {
  Write-Warning 'Oryc is already uninstalled.'
  return
}
if ($keys.Count -gt 1) {
  throw "Found $($keys.Count) Oryc installations; uninstall from Windows Settings instead."
}

Uninstall-ChocolateyPackage -PackageName 'oryc' `
  -FileType 'exe' `
  -SilentArgs '/S' `
  -File $keys[0].UninstallString.Trim('"') `
  -ValidExitCodes @(0)
