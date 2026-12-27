# Builds oryc.<Version>.nupkg for a published release.
param(
  [Parameter(Mandatory)][string]$Version,
  [string]$Tag = "v$Version"
)
$ErrorActionPreference = 'Stop'

$release = "https://github.com/izzet/oryc/releases"
$url = "$release/download/$Tag/Oryc_${Version}_x64-setup.exe"
$installer = Join-Path ([IO.Path]::GetTempPath()) "Oryc_${Version}_x64-setup.exe"
Invoke-WebRequest -Uri $url -OutFile $installer

$values = @{
  '__URL__'           = $url
  '__CHECKSUM__'      = (Get-FileHash $installer -Algorithm SHA256).Hash
  '__ICON_URL__'      = "https://cdn.jsdelivr.net/gh/izzet/oryc@$Tag/brand/icon/oryc-256.png"
  '__RELEASE_NOTES__' = "$release/tag/$Tag"
}

# Fill in a copy so the templates in the repository stay untouched.
$stage = Join-Path ([IO.Path]::GetTempPath()) "oryc-choco-$Version"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path "$stage/tools" -Force | Out-Null
foreach ($file in 'oryc.nuspec', 'tools/chocolateyinstall.ps1', 'tools/chocolateyuninstall.ps1') {
  $text = Get-Content (Join-Path $PSScriptRoot $file) -Raw
  foreach ($key in $values.Keys) { $text = $text.Replace($key, $values[$key]) }
  if ($text -match '__[A-Z_]+__') { throw "Unresolved placeholder in $file." }
  Set-Content -Path (Join-Path $stage $file) -Value $text -NoNewline
}
choco pack (Join-Path $stage 'oryc.nuspec') --version $Version --outputdirectory (Get-Location).Path
if ($LASTEXITCODE -ne 0) { throw 'choco pack failed.' }
