#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DEST_BIN="${1:-${HOME}/.local/bin/macaxctl}"

bash "${ROOT_DIR}/scripts/build.sh"
mkdir -p "$(dirname "$DEST_BIN")"
cp "${ROOT_DIR}/build/macaxctl" "$DEST_BIN"
chmod +x "$DEST_BIN"
echo "[macaxctl] Installed to ${DEST_BIN}"
"$DEST_BIN" --help | head -n 4
