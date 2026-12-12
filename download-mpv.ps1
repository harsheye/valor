$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$repoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$archive = Join-Path $repoRoot 'mpv-dev.7z'
$mpvDir = Join-Path $repoRoot 'libmpv'
$release = Invoke-RestMethod -Uri 'https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest' -Headers @{'User-Agent'='Valor-build'}
$asset = $release.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-\d+.*\.7z$' } | Select-Object -First 1
if (-not $asset) { throw 'The latest mpv-winbuild release has no x86_64 development archive.' }
Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archive
New-Item -ItemType Directory -Path $mpvDir -Force | Out-Null
$sevenZip = Get-Command 7z.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
if (-not $sevenZip) { $sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe' }
if (-not (Test-Path $sevenZip)) { throw '7-Zip is required to extract mpv-dev.7z.' }
& $sevenZip x -y "-o$mpvDir" $archive | Out-Host
if ($LASTEXITCODE -ne 0) { throw '7-Zip could not extract the mpv development archive.' }
$importLibrary = Join-Path $mpvDir 'libmpv.dll.a'
if (-not (Test-Path $importLibrary) -or -not (Test-Path (Join-Path $mpvDir 'libmpv-2.dll'))) { throw 'The archive is missing libmpv files.' }
Copy-Item $importLibrary (Join-Path $mpvDir 'mpv.lib') -Force
Copy-Item $importLibrary (Join-Path $mpvDir 'mpv-2.lib') -Force
