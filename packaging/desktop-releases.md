# Valor desktop releases

## macOS

Run `packaging/build-macos.sh --dmg` on a Mac with Rust, Xcode command line tools, Python 3, mpv and FFmpeg. The script copies the disk image to `dist/macos/Valor.dmg`. The CPU architecture matches the native Rust target.

For distribution, configure the Developer ID Application identity in the build keychain and set `VALOR_MAC_SIGN_IDENTITY` to its name. Set `VALOR_NOTARY_PROFILE` to a Keychain profile created with `xcrun notarytool store-credentials`. The script signs nested code, the app and the DMG, submits the DMG, and staples the ticket. Without the identity, the app has a local ad hoc signature. Without the profile, notarization is skipped.

Install Valor in Applications before testing sign-in on macOS 13 or newer. Confirm the entry under System Settings → General → Login Items. Allow local network access when using Network, Cast or hosting. macOS can ask for file access when scanning protected locations.

## Windows x64

For a cross-build, install Rust's `x86_64-pc-windows-gnu` target, MinGW-w64, NSIS and 7-Zip. Extract the Windows mpv development archive used by `download-mpv.ps1` into `libmpv`. Set `VALOR_WINDOWS_TOOLS` to the directory containing the two Windows FFmpeg programs and FFmpeg-LICENSE.txt from `download-ffmpeg.ps1`.

Run `packaging/build-windows.sh`. It builds the NSIS installer from `packaging/Valor.nsi`, extracts it to a temporary directory and compares the packaged files and license notices with their sources. To sign, install osslsigncode and set `VALOR_WINDOWS_PFX` and `VALOR_WINDOWS_PASSWORD_FILE` to paths outside the repository. The script signs the application before packaging, then signs the installer. Without a PFX the outputs are unsigned.

Install before enabling startup or firewall rules. Both use the program path. Check Startup Apps after enabling sign-in. With background mode enabled, confirm the tray icon opens and quits Valor. On a trusted private network, allow the rules in Settings → Permissions, confirm the Windows prompt and test discovery, hosting and casting. Remove the rules from the same page to undo the change.

## Verification

On Windows, run `Valor-Setup.exe` with a fresh user profile and check that **Install** creates a desktop shortcut. Open a video, change a setting, and remove the shortcut. Run Setup again and check that **Update** appears. With Valor still open, cancel the locked-file prompt and verify the original files are unchanged. Quit from the tray, wait for background cleanup, and retry. Confirm the video history and setting survive and the shortcut stays removed. Repeat with a previous release installed in `%LOCALAPPDATA%\Valor`.

Test folder recovery by adding a removable folder, disconnecting it and rescanning. Reconnect at the same path and check that scanning resumes. If access was denied, review system permissions, then retry the folder. For network checks, lack of device replies alone does not establish denial.

After building both platforms, regenerate and check the hashes from `dist`.

```sh
shasum -a 256 macos/Valor.dmg windows/Valor-Setup.exe windows/valor-app.exe \
  windows/libmpv-2.dll windows/tools/ffmpeg.exe windows/tools/ffprobe.exe > SHA256SUMS
shasum -a 256 -c SHA256SUMS
```
