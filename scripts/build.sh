#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/build"
mkdir -p "$OUT_DIR"

echo "[macaxctl] Compiling single-file Swift binary with swiftc -O..."
swiftc -O "${ROOT_DIR}/Sources/macaxctl/main.swift" -o "${OUT_DIR}/macaxctl"
chmod +x "${OUT_DIR}/macaxctl"
file "${OUT_DIR}/macaxctl"
ls -lh "${OUT_DIR}/macaxctl"

if command -v cargo >/dev/null 2>&1 && [[ -f "${ROOT_DIR}/rust/Cargo.toml" ]]; then
  echo "[macaxctl-rs] Compiling zero-crate Rust binary with cargo build --release..."
  TARGET_DIR="${CARGO_TARGET_DIR:-${OUT_DIR}/rust-target}"
  CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release --manifest-path "${ROOT_DIR}/rust/Cargo.toml"
  cp "${TARGET_DIR}/release/macaxctl-rs" "${OUT_DIR}/macaxctl-rs"
  chmod +x "${OUT_DIR}/macaxctl-rs"
  file "${OUT_DIR}/macaxctl-rs"
  ls -lh "${OUT_DIR}/macaxctl-rs"
fi
