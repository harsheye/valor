# Install the Windows x64 FFmpeg tools beside local Valor builds.
[CmdletBinding()]
param([switch]$Force, [switch]$Nvenc13)
$ErrorActionPreference = 'Stop'
$version = '9.1'
$hash = 'B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD'
if ($Nvenc13) {
    # This build works with NVENC API 13.0 drivers.
    $version = '8.1.1'
    $hash = '6F58CE889F59C311410F7D2B18895B33C03456463486F3B1EBC93D97A0F54541'
}
$name = "ffmpeg-$version-essentials_build"
$url = "https://github.com/GyanD/codexffmpeg/releases/download/$version/$name.zip"
$target = Join-Path $PSScriptRoot 'target'
[void][IO.Directory]::CreateDirectory($target)
$zip = Join-Path $target "valor-ffmpeg-$version.zip"
if (!(Test-Path -LiteralPath $zip) -or (Get-FileHash -LiteralPath $zip).Hash -ne $hash) {
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
}
if ((Get-FileHash -LiteralPath $zip).Hash -ne $hash) { throw 'FFmpeg archive checksum mismatch' }

Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    foreach ($profileName in @('debug', 'release')) {
        $tools = Join-Path $target "$profileName\tools"
        [void][IO.Directory]::CreateDirectory($tools)
        foreach ($entryName in @('bin/ffmpeg.exe', 'bin/ffprobe.exe', 'LICENSE')) {
            $entry = $archive.GetEntry("$name/$entryName")
            if (!$entry) { throw "Missing $entryName in archive" }
            $fileName = if ($entryName -eq 'LICENSE') { 'FFmpeg-LICENSE.txt' } else { $entry.Name }
            $dest = Join-Path $tools $fileName
            if ((Test-Path -LiteralPath $dest) -and !$Force) {
                $source = $entry.Open()
                try { $expected = (Get-FileHash -InputStream $source).Hash }
                finally { $source.Dispose() }
                if ((Get-FileHash -LiteralPath $dest).Hash -ne $expected) {
                    throw "$dest differs from the pinned build. Use -Force to replace it."
                }
                continue
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
        }
        Write-Output "FFmpeg $version and ffprobe ready in $tools"
    }
}
finally { $archive.Dispose() }
