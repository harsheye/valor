@echo off
setlocal
set "INSTALL_DIR=%LOCALAPPDATA%\Valor"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$d=$env:LOCALAPPDATA + '\Valor'; New-Item -ItemType Directory -Force -Path $d | Out-Null; Copy-Item -LiteralPath '%~dp0valor-app.exe' -Destination $d -Force; Copy-Item -LiteralPath '%~dp0libmpv-2.dll' -Destination $d -Force; if (Test-Path -LiteralPath '%~dp0tools') { Copy-Item -LiteralPath '%~dp0tools' -Destination $d -Recurse -Force }; $w=New-Object -ComObject WScript.Shell; $s=$w.CreateShortcut($w.SpecialFolders('Desktop') + '\Valor.lnk'); $s.TargetPath=$d + '\valor-app.exe'; $s.WorkingDirectory=$d; $s.Description='Valor media player'; $s.Save(); Start-Process ($d + '\valor-app.exe')"
if errorlevel 1 exit /b 1
echo Valor was installed to %INSTALL_DIR%
exit /b 0
