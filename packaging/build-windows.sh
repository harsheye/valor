#!/bin/sh
# Cross-build from macOS with MinGW, NSIS and the pinned Windows media tools.
set -eu
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
out=dist/windows
tools=${VALOR_WINDOWS_TOOLS:-target/winbuild/tools}
mkdir -p "$out/tools"
test -f libmpv/libmpv-2.dll
cp libmpv/libmpv.dll.a libmpv/libmpv-2.dll.a
cargo build --locked --release -p valor-app --target "$target"
cp "target/$target/release/valor-app.exe" "$out/"
cp libmpv/libmpv-2.dll packaging/Valor-README.txt "$out/"
cp "$tools/ffmpeg.exe" "$tools/ffprobe.exe" "$tools/FFmpeg-LICENSE.txt" "$out/tools/"
sign_windows() {
    if [ -n "${VALOR_WINDOWS_PFX:-}" ]; then
        : "${VALOR_WINDOWS_PASSWORD_FILE:?Set a password file outside the repository}"
        osslsigncode sign -pkcs12 "$VALOR_WINDOWS_PFX" -readpass "$VALOR_WINDOWS_PASSWORD_FILE" \
            -h sha256 -ts http://timestamp.digicert.com -in "$1" -out "$1.signed"
        osslsigncode verify -in "$1.signed"
        mv "$1.signed" "$1"
    fi
}
sign_windows "$out/valor-app.exe"
makensis packaging/Valor.nsi
sign_windows "$out/Valor-Setup.exe"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
7zz x -y -o"$dir" "$out/Valor-Setup.exe" >/dev/null
for part in valor-app.exe libmpv-2.dll Valor-README.txt tools/ffmpeg.exe tools/ffprobe.exe tools/FFmpeg-LICENSE.txt; do
    cmp "$out/$part" "$dir/$part"
done
for notice in packaging/licenses/*.txt; do
    cmp "$notice" "$dir/Licenses/${notice##*/}"
done
echo "Installer payload verified"
