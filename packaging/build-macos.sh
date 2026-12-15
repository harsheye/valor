#!/bin/sh
# Build a local macOS app that Finder can offer for audio files.
set -eu
cd "$(dirname "$0")/.."
if command -v brew >/dev/null; then
    export LIBRARY_PATH="$(brew --prefix)/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
cargo build -p valor-app
root=target/debug/Valor.app/Contents
mkdir -p "$root/MacOS"
cp target/debug/valor-app "$root/MacOS/Valor"
cat >"$root/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Valor</string>
<key>CFBundleIdentifier</key><string>com.valor.Valor</string>
<key>CFBundleExecutable</key><string>Valor</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleDocumentTypes</key><array><dict><key>CFBundleTypeName</key><string>Audio</string><key>CFBundleTypeRole</key><string>Viewer</string><key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>public.audio</string><string>public.mp3</string><string>public.flac</string><string>public.mpeg-4-audio</string><string>com.microsoft.waveform-audio</string></array></dict></array>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign -fs - target/debug/Valor.app
