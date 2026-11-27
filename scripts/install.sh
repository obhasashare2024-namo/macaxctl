#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DEST_BIN="${1:-${HOME}/.local/bin/macaxctl}"
DEST_DIR="$(dirname "$DEST_BIN")"

bash "${ROOT_DIR}/scripts/build.sh"
mkdir -p "$DEST_DIR"
cp "${ROOT_DIR}/build/macaxctl" "$DEST_BIN"
chmod +x "$DEST_BIN"
echo "[macaxctl] Installed to ${DEST_BIN}"
"$DEST_BIN" --help | head -n 4

if [[ -x "${ROOT_DIR}/build/macaxctl-rs" ]]; then
  cp "${ROOT_DIR}/build/macaxctl-rs" "${DEST_DIR}/macaxctl-rs"
  chmod +x "${DEST_DIR}/macaxctl-rs"
  echo "[macaxctl-rs] Installed to ${DEST_DIR}/macaxctl-rs"
fi
