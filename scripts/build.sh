#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/build"
mkdir -p "$OUT_DIR"

echo "[macaxctl] Compiling zero-crate pure Rust binary with cargo build --release..."
TARGET_DIR="${CARGO_TARGET_DIR:-${OUT_DIR}/rust-target}"
CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release --manifest-path "${ROOT_DIR}/rust/Cargo.toml"
cp "${TARGET_DIR}/release/macaxctl-rs" "${OUT_DIR}/macaxctl"
chmod +x "${OUT_DIR}/macaxctl"
file "${OUT_DIR}/macaxctl"
ls -lh "${OUT_DIR}/macaxctl"

if [[ "${MACAXCTL_WITH_SWIFT:-0}" == "1" ]] && [[ -f "${ROOT_DIR}/Sources/macaxctl/main.swift" ]]; then
  echo "[macaxctl-swift] Optional legacy Swift build..."
  swiftc -O "${ROOT_DIR}/Sources/macaxctl/main.swift" -o "${OUT_DIR}/macaxctl-swift"
  chmod +x "${OUT_DIR}/macaxctl-swift"
fi
