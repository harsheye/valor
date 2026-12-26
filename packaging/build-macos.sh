#!/bin/sh
# Build a local macOS app that Finder can offer for audio files.
set -eu
cd "$(dirname "$0")/.."
if command -v brew >/dev/null; then
    export LIBRARY_PATH="$(brew --prefix)/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
profile=debug
case "${1:-}" in
    --dmg) profile=release; cargo build --locked --release -p valor-app ;;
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
<key>CFBundleShortVersionString</key><string>1.1.4</string>
<key>CFBundleVersion</key><string>1.1.4</string>
<key>NSLocalNetworkUsageDescription</key><string>Valor finds nearby screens and media servers and streams your selected media to devices on your local network.</string>
<key>NSBonjourServices</key><array>
<string>_googlecast._tcp</string><string>_airplay._tcp</string>
<string>_ecp-roku._tcp</string><string>_amzn-wplay._tcp</string>
</array>
<key>NSDesktopFolderUsageDescription</key><string>Scan and play media in Desktop folders you select.</string>
<key>NSDocumentsFolderUsageDescription</key><string>Scan and play media in Documents folders you select.</string>
<key>NSDownloadsFolderUsageDescription</key><string>Scan and play media in Downloads folders you select.</string>
<key>NSRemovableVolumesUsageDescription</key><string>Scan and play media on removable drives you select.</string>
<key>NSNetworkVolumesUsageDescription</key><string>Scan and play media on network drives you select.</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
if [ "$profile" = release ]; then
    rm -rf "$root/Frameworks"
    mkdir -p "$root/Resources/Licenses"
    cp packaging/licenses/*.txt "$root/Resources/Licenses/"
    python3 packaging/bundle-macos.py "$root"
    mkdir -p "$root/Resources"
    sips -s format icns assets/valor.png --out "$root/Resources/Valor.icns"
    plutil -insert CFBundleIconFile -string Valor.icns "$root/Info.plist"
fi
if [ -n "${VALOR_MAC_SIGN_IDENTITY:-}" ]; then
    codesign --force --timestamp --options runtime --sign "$VALOR_MAC_SIGN_IDENTITY" "$app"
else
    codesign -fs - "$app"
fi
codesign --verify --deep --strict "$app"
if [ "$profile" = release ]; then
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    ditto "$app" "$stage/Valor.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -ov -format UDZO -volname Valor -srcfolder "$stage" "$out/Valor.dmg"
    if [ -n "${VALOR_MAC_SIGN_IDENTITY:-}" ]; then
        codesign --force --timestamp --sign "$VALOR_MAC_SIGN_IDENTITY" "$out/Valor.dmg"
        if [ -n "${VALOR_NOTARY_PROFILE:-}" ]; then
            xcrun notarytool submit "$out/Valor.dmg" --keychain-profile "$VALOR_NOTARY_PROFILE" --wait
            xcrun stapler staple "$out/Valor.dmg"
            xcrun stapler validate "$out/Valor.dmg"
        fi
    elif [ -n "${VALOR_NOTARY_PROFILE:-}" ]; then
        echo "Set VALOR_MAC_SIGN_IDENTITY for notarization" >&2
        exit 1
    fi
    hdiutil verify "$out/Valor.dmg"
    mkdir -p dist/macos
    cp "$out/Valor.dmg" dist/macos/Valor.dmg
fi
