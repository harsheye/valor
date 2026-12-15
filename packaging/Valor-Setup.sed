[Version]
Class=IEXPRESS
SEDVersion=3

[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=1
HideExtractAnimation=1
UseLongFileName=1
InsideCompressed=0
CAB_Fixed_Size=0
CAB_Resv_CodeSigning=0
RebootMode=N
InstallPrompt=This will install Valor for the current Windows user.
DisplayLicense=
FinishMessage=Valor was installed. A desktop shortcut has been created.
TargetName=Valor-Setup.exe
FriendlyName=Valor Media Player
AppLaunched=Valor-Install.cmd
PostInstallCmd=<None>
AdminQuietInstCmd=
UserQuietInstCmd=Valor-Install.cmd
SourceFiles=SourceFiles

[SourceFiles]
SourceFiles0=Valor-Windows-x64\
SourceFiles1=Valor-Windows-x64\tools\

[SourceFiles0]
valor-app.exe=
libmpv-2.dll=
Valor-Install.cmd=
Valor-README.txt=
[SourceFiles1]
ffmpeg.exe=
ffprobe.exe=
FFmpeg-LICENSE.txt=

