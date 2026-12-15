#!/bin/sh
# Build a local macOS app that Finder can offer for audio files.
set -eu
cd "$(dirname "$0")/.."
if command -v brew >/dev/null; then
    export LIBRARY_PATH="$(brew --prefix)/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
profile=debug
case "${1:-}" in
    --dmg) profile=release; cargo build --release -p valor-app ;;
    "") cargo build -p valor-app ;;
    *) echo "Usage: $0 [--dmg]" >&2; exit 2 ;;
esac
out="target/$profile"
app="$out/Valor.app"
root="$app/Contents"
mkdir -p "$root/MacOS"
cp "$out/valor-app" "$root/MacOS/Valor"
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
if [ "$profile" = release ]; then
    rm -rf "$root/Frameworks"
    python3 packaging/bundle-macos.py "$root"
    mkdir -p "$root/Resources"
    sips -s format icns assets/valor.png --out "$root/Resources/Valor.icns"
    plutil -insert CFBundleIconFile -string Valor.icns "$root/Info.plist"
fi
codesign -fs - "$app"
codesign --verify --deep --strict "$app"
if [ "$profile" = release ]; then
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    ditto "$app" "$stage/Valor.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -ov -format UDZO -volname Valor -srcfolder "$stage" "$out/Valor.dmg"
    hdiutil verify "$out/Valor.dmg"
fi
