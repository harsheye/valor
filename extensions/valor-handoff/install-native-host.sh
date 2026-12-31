#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <chrome-extension-id> [path-to-valor-binary]" >&2
  exit 1
fi

EXT_ID="$1"
VALOR_BIN="${2:-}"
if [[ -z "$VALOR_BIN" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
  REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
  for candidate in \
    "/Applications/Valor.app/Contents/MacOS/valor" \
    "$REPO_ROOT/target/release/valor" \
    "$REPO_ROOT/target/debug/valor"; do
    if [[ -x "$candidate" ]]; then
      VALOR_BIN="$candidate"
      break
    fi
  done
fi

if [[ -z "$VALOR_BIN" || ! -x "$VALOR_BIN" ]]; then
  echo "Valor binary not found. Pass its path as the second argument." >&2
  exit 1
fi

HOST_DIR="$HOME/.valor/native-host"
HOST_WRAPPER="$HOST_DIR/valor-handoff"
mkdir -p "$HOST_DIR"
chmod 700 "$HOST_DIR"

cat > "$HOST_WRAPPER" <<EOF
#!/bin/sh
exec "$VALOR_BIN" --valor-native-messaging
EOF
chmod 755 "$HOST_WRAPPER"

MANIFEST_JSON=$(cat <<EOF
{
  "name": "io.valor.handoff",
  "description": "Valor browser download handoff",
  "path": "$HOST_WRAPPER",
  "type": "stdio",
  "allowed_origins": [
    "chrome-extension://$EXT_ID/"
  ]
}
EOF
)

INSTALLED=0
for dir in \
  "$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts" \
  "$HOME/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts" \
  "$HOME/Library/Application Support/Chromium/NativeMessagingHosts" \
  "$HOME/Library/Application Support/Microsoft Edge/NativeMessagingHosts" \
  "$HOME/Library/Application Support/Arc/User Data/NativeMessagingHosts"; do
  PARENT="$(dirname "$dir")"
  if [[ -d "$PARENT" ]]; then
    mkdir -p "$dir"
    printf '%s\n' "$MANIFEST_JSON" > "$dir/io.valor.handoff.json"
    echo "Installed native host manifest: $dir/io.valor.handoff.json"
    INSTALLED=$((INSTALLED + 1))
  fi
done

if [[ "$INSTALLED" -eq 0 ]]; then
  CHROME_DIR="$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts"
  mkdir -p "$CHROME_DIR"
  printf '%s\n' "$MANIFEST_JSON" > "$CHROME_DIR/io.valor.handoff.json"
  echo "Installed native host manifest: $CHROME_DIR/io.valor.handoff.json"
fi
