#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/build"
mkdir -p "$OUT_DIR"

echo "[macaxctl] Compiling single-file native binary with swiftc -O..."
swiftc -O "${ROOT_DIR}/Sources/macaxctl/main.swift" -o "${OUT_DIR}/macaxctl"
chmod +x "${OUT_DIR}/macaxctl"
file "${OUT_DIR}/macaxctl"
ls -lh "${OUT_DIR}/macaxctl"
