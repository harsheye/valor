Unicode true
Name "Valor"
OutFile "../dist/windows/Valor-Setup.exe"
InstallDir "$LOCALAPPDATA\Valor"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "../assets/valor.ico"
!include "MUI2.nsh"
!include "LogicLib.nsh"
Var Action
Var Description
Var ProgressTitle
Var FinishTitle

!define MUI_ICON "../assets/valor.ico"
!define MUI_WELCOMEPAGE_TITLE "$Action Valor"
!define MUI_WELCOMEPAGE_TEXT "$Description"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowAction
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "$ProgressTitle"
!define MUI_PAGE_HEADER_SUBTEXT "Please wait while Setup copies the program files."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "$FinishTitle"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$FinishTitle"
!define MUI_FINISHPAGE_TEXT "Valor is ready to use. Click Finish to close Setup."
!define MUI_FINISHPAGE_RUN "$INSTDIR\valor-app.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ; Earlier releases did not write an uninstall key.
  IfFileExists "$INSTDIR\valor-app.exe" update
  StrCpy $Action "Install"
  StrCpy $ProgressTitle "Installing Valor"
  StrCpy $FinishTitle "Valor installed"
  StrCpy $Description "Setup will install Valor for your Windows account and create a desktop shortcut.$\r$\n$\r$\nDestination folder$\r$\n$INSTDIR"
  Return
update:
  StrCpy $Action "Update"
  StrCpy $ProgressTitle "Updating Valor"
  StrCpy $FinishTitle "Valor updated"
  StrCpy $Description "Setup found Valor in this folder.$\r$\n$INSTDIR$\r$\n$\r$\nQuit Valor, including the system tray icon, before updating. Your library, watch history and settings will stay in place."
FunctionEnd

Function ShowAction
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$Action"
FunctionEnd

; Test write access without truncating files. A background cache worker can
; keep the executable open even after the player window has closed.
Function CheckFile
  IfFileExists "$0" 0 done
retry:
  System::Call 'kernel32::CreateFileW(w r0, i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r1'
  ${If} $1 == -1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Setup cannot replace $0.$\r$\n$\r$\nQuit Valor from the system tray and wait for any background playback or cache cleanup to finish. Check that you can write to this folder, then click Retry." /SD IDCANCEL IDRETRY retry
    SetErrorLevel 1
    Abort
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r1)'
done:
FunctionEnd

Section "Valor"
  SetShellVarContext current
  ; Check all destinations before replacing any part of the old installation.
  StrCpy $0 "$INSTDIR\valor-app.exe"
  Call CheckFile
  StrCpy $0 "$INSTDIR\libmpv-2.dll"
  Call CheckFile
  StrCpy $0 "$INSTDIR\Valor-README.txt"
  Call CheckFile
  StrCpy $0 "$INSTDIR\tools\ffmpeg.exe"
  Call CheckFile
  StrCpy $0 "$INSTDIR\tools\ffprobe.exe"
  Call CheckFile
  StrCpy $0 "$INSTDIR\tools\FFmpeg-LICENSE.txt"
  Call CheckFile
  SetOutPath "$INSTDIR"
  File "../dist/windows/valor-app.exe"
  File "../dist/windows/libmpv-2.dll"
  File "Valor-README.txt"
  SetOutPath "$INSTDIR\Licenses"
  File "licenses/*.txt"
  SetOutPath "$INSTDIR\tools"
  File "../dist/windows/tools/ffmpeg.exe"
  File "../dist/windows/tools/ffprobe.exe"
  File "../dist/windows/tools/FFmpeg-LICENSE.txt"
  SetOutPath "$INSTDIR"
  ${If} $Action == "Install"
    CreateShortcut "$DESKTOP\Valor.lnk" "$INSTDIR\valor-app.exe"
  ${EndIf}
SectionEnd
