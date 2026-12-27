$ErrorActionPreference = 'Stop'

# The release workflow replaces the URL and checksum with those of the
# version's installer.
Install-ChocolateyPackage -PackageName 'oryc' `
  -FileType 'exe' `
  -SilentArgs '/S' `
  -Url64bit '__URL__' `
  -Checksum64 '__CHECKSUM__' `
  -ChecksumType64 'sha256' `
  -ValidExitCodes @(0)
