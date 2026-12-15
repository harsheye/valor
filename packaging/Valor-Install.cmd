@echo off
setlocal
set "VALOR_SOURCE=%~dp0"
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $src=$env:VALOR_SOURCE; $d=Join-Path $env:LOCALAPPDATA 'Valor'; $tools=Join-Path $d 'tools'; New-Item -ItemType Directory -Force -Path $tools | Out-Null; $from=Join-Path $src 'tools'; if (!(Test-Path -LiteralPath $from)) { $from=$src }; foreach($f in 'ffmpeg.exe','ffprobe.exe','FFmpeg-LICENSE.txt'){Copy-Item -LiteralPath (Join-Path $from $f) -Destination $tools -Force}; foreach($f in 'valor-app.exe','libmpv-2.dll'){Copy-Item -LiteralPath (Join-Path $src $f) -Destination $d -Force}; $w=New-Object -ComObject WScript.Shell; $s=$w.CreateShortcut($w.SpecialFolders('Desktop') + '\Valor.lnk'); $s.TargetPath=$d + '\valor-app.exe'; $s.WorkingDirectory=$d; $s.Description='Valor media player'; $s.Save(); Start-Process ($d + '\valor-app.exe') -WorkingDirectory $d"
if errorlevel 1 exit /b 1
exit /b 0
