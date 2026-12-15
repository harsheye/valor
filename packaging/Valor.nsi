Unicode true
Name "Valor"
OutFile "../dist/windows/Valor-Setup.exe"
InstallDir "$LOCALAPPDATA\Valor"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "../assets/valor.ico"
!include "MUI2.nsh"
!define MUI_ICON "../assets/valor.ico"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\valor-app.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Section "Valor"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "../dist/windows/valor-app.exe"
  File "../dist/windows/libmpv-2.dll"
  File "Valor-README.txt"
  SetOutPath "$INSTDIR\tools"
  File "../dist/windows/tools/ffmpeg.exe"
  File "../dist/windows/tools/ffprobe.exe"
  File "../dist/windows/tools/FFmpeg-LICENSE.txt"
  SetOutPath "$INSTDIR"
  CreateShortcut "$DESKTOP\Valor.lnk" "$INSTDIR\valor-app.exe"
SectionEnd
