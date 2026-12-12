# macaxctl

**Zero-Dependency Single-Binary Pure Rust macOS UI Automation & Local Vision OCR CLI (`Strict Zero-Focus Default + Explicit Momentary Restore-Focus Fallback`)**

[![Release](https://img.shields.io/badge/Release-v1.1.0-blue.svg)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20CoreGraphics%20%7C%20Vision-blueviolet.svg)](rust/src/main.rs)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 Releases (v1.1.0)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0) | [📂 Packages](packages/) | [🤖 Agent Skill](skills/macaxctl/SKILL.md)

---

## Overview

`macaxctl` (evolved from `mac-axocr`) is a **zero-external-crate pure Rust CLI (`rust/src/main.rs`)** for deterministic macOS desktop, Qt, Electron, Catalyst, and Chromium UI automation with **zero remote LLM calls**, **zero third-party crate dependencies**, and **no private SkyLight SPIs**. (Legacy Swift source remains archived under `Sources/`.)

Instead of stealing focus or bypassing user safeguards, `macaxctl` enforces a **Strict Zero-Focus Default (`--focus never`)** and **permanently disables forced focus stealing** (`--force-focus`, `--no-restore-focus`, `--focus always`, `--mode cgevent`, and `--activate` all exit with `14` `PolicyBlocked`). Only when a caller explicitly opts into fallback (`--focus fallback` or `--allow-focus-fallback`, alias `--focus auto`) will `macaxctl` perform L0/L1 zero-focus first and escalate to a **Momentary Focus-Steal + Mandatory Immediate Restore** (`L2`) if L0/L1 cannot progress:

```mermaid
flowchart TD
    A["CLI Command (click / key / paste / menu / scroll / capture)"] --> G0{"Forbidden Forced Flags?"}
    G0 -- "--force-focus / --no-restore-focus / --focus always / --mode cgevent / --activate" --> X["Exit 14 (POLICY_BLOCKED)"]
    G0 -- "Allowed" --> B{"Focus Mode"}
    B -- "Default / --focus never / --no-activate" --> C["L0 / L1 Strict Zero-Focus Execution"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / screencapture -o"]
    D --> E{"Succeeded / State Changed?"}
    E -- "Yes" --> F["Done (focusRestored: false)"]
    E -- "No (Default never)" --> F4["Exit 4 / Exit 2 (Refuse Focus Steal)"]
    B -- "--focus fallback / --allow-focus-fallback" --> C2["Try L0 / L1 Zero-Focus First"]
    C2 -- "Succeeded" --> F
    C2 -- "No and --no-auto-fallback" --> G["Exit 13 (UNCERTAIN - Prevent Double-Click)"]
    C2 -- "No and Target Still Present" --> H["Acquire flock + Human Idle Check (< 0.8s, self-restore grace)"]
    H --> I["Snapshot prevApp + prevWindow + prevMouseLoc + Pasteboard"]
    I --> J["Same-Space Raise / Cross-Space Activate + Hit-Test"]
    J --> K["CGEvent Click / Scroll / Cmd+V Paste + Verify"]
    K --> L["Mandatory Signal-Safe Immediate Restore (Cursor -> prevApp -> prevWindow)"]
```

---

## Core Capabilities

1. **Strict Zero-Focus Default (`never`)**:
   - **Shadowless Background Window Capture (`screencapture -o -l <windowId>`)**: `capture` strips macOS window drop-shadows (`-o`) so captured PNG dimensions match logical `status` window bounds 1:1 (eliminating shadow offset drift in `--boxes` OCR and coordinate math), capturing occluded Chromium/desktop windows without stealing foreground focus.
   - **Native `AXPress` + State-Diff Verification (`AXSnapshot`)**: Before triggering `kAXPressAction`, snapshots window title, element `AXValue`/`AXEnabled`/`AXFocused`, and subtree text digest, then polls (`80ms` steps up to `0.65s`) to verify real UI state changes and prevent silent false positives.
   - **Background Keyboard & Scroll Delivery (`CGEventPostToPid`)**: Uses a `.privateState` `CGEventSource` with `localEventsSuppressionInterval = 0.0` for `key`, `click --x/--y`, and `scroll` (`CGEventCreateScrollWheelEvent2`), never locking real user input.
   - **Non-Intrusive Menu Bar Traversal**: `menu --path "App>Preferences..."` inspects existing `AXChildren` first and only executes `AXPress` on the leaf `AXMenuItem`, avoiding stuck background AppKit dropdown menus.
2. **Explicit Momentary Focus-Steal + Mandatory Immediate Restore (`--focus fallback`)**:
   - **Concurrency Lock**: Global `flock` at `/tmp/macaxctl.focus.lock` (`5s` timeout, exit `11`) serializes concurrent focus/cursor/clipboard actions.
   - **Human Input Yielding (with Self-Restore Grace)**: Checks `CGEventSourceSecondsSinceLastEventType` (`< 0.8s`) and active modifiers (`Cmd/Shift/Opt/Ctrl`), aborting cleanly with exit `12` (`USER_ACTIVE`). Distinguishes `macaxctl`'s own recent `CGWarpMouseCursorPosition` restore (`< 1.5s`, `<= 4px` cursor delta, no key/modifier activity) so sequential `--focus fallback` steps do not self-block while real human input still aborts immediately.
   - **Top-Window Hit-Test**: Verifies via `CGWindowListCopyWindowInfo` that `(x, y)` is owned by the target PID before dispatching `CGEvent`.
   - **Mandatory Atomic Snapshot & Signal-Safe Restoration**: Always snapshots cursor location, frontmost app PID, exact focused `AXWindow`, and full multi-type `NSPasteboardItem` contents, and always restores cursor, previous app, and exact window (`kAXRaiseAction`) via `SIGINT`/`SIGTERM`/`SIGHUP` handlers and `/tmp/macaxctl.restore.json` self-healing (no `--no-restore-focus` bypass exists).
3. **In-Process Apple Vision OCR (`--boxes`, `--ocr-text`, `--fallback-ocr`) & Diagnostics (`doctor`, `scroll`, `--nx/--ny`, Policy Guard)**:
   - Runs `VNRecognizeTextRequest` (`zh-Hant`, `zh-Hans`, `en-US`, `ja-JP`) natively in-process.
   - Includes `doctor` preflight, window-relative `--nx/--ny` (`0..1000`), `scroll` (`--dy`, `--dx`, `--repeat`), `--read-only` / `--safety-guard` / `--audit-log` policy controls, and `postState` reporting.

---

## Build & Install

The default local CLI is the **zero-external-crate pure Rust binary** (`rust/src/main.rs` -> `macaxctl`, `~555 KB` `x86_64` Release with `opt-level=3, lto=true, strip=true`).

### Requirements
- macOS 14.0+ (verified on **Intel x86_64 macOS 15.7.3 Sequoia**, Rust `stable-x86_64-apple-darwin`)
- Rust (`cargo` / `rustc`) and macOS system frameworks (`ApplicationServices`, `AppKit`, `CoreFoundation`, `CoreGraphics`, `Foundation`, `ImageIO`, `Vision`)
- Accessibility (`AXIsProcessTrusted`) and Screen Recording permissions granted to the invoking terminal/runner

### Quick Build & Install
```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
./scripts/build.sh
# Installs pure Rust binary to ~/.local/bin/macaxctl
./scripts/install.sh
```

Or build directly with Cargo:
```bash
cargo build --release --manifest-path rust/Cargo.toml
```

---

## CLI Reference

```text
macaxctl doctor  [--app <AppName>] [--json]
macaxctl status  [--app <AppName>] [--all-spaces] [--json]
macaxctl tree    --app <AppName> [--role AXButton,AXLink,AXStaticText,AXTextField] [--query <text>] [--min-y <px>] [--max-depth <n>] [--scope window|all|menubar] [--json]
macaxctl click   (--app <AppName> (--title <text> | --ocr-text <text>) [--focus never|fallback] [--allow-focus-fallback] ... | --app <AppName> --nx <0..1000> --ny <0..1000> | --app <AppName> --x <x> --y <y>) [--intent <str>] [--safety-guard] [--safety-ack <token>] [--audit-log <path>] [--json]
macaxctl key     --app <AppName> --key <name> [--cmd] [--shift] [--opt] [--ctrl] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
                 Supported keys: a..z, 0..9, enter/return, tab, space, backspace/delete, esc, left/right/up/down, home, end, pageup, pagedown, comma(,), period(.), slash(/), minus(-), equal(=)
macaxctl paste   --app <AppName> (--text <str> | --stdin) [--title <inputTitle> ...] [--submit] [--restore-clipboard] [--concealed] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
macaxctl menu    --app <AppName> --path "Menu>Item" [--delimiter ">"] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
macaxctl scroll  --app <AppName> [--dy <-8>] [--dx <0>] [--repeat <1>] [--x <x> --y <y> | --nx <0..1000> --ny <0..1000>] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
macaxctl wait    --app <AppName> (--appear <text> | --disappear <text>) [--role ...] [--scope window|all] [--contains] [--auto-press "Allow,Always Allow"] [--timeout 45] [--interval 2] [--tail 25] [--capture-out <pngPath>] [--json]
macaxctl capture --app <AppName> [--out <pngPath>] [--ocr] [--boxes] [--bounds | --full] [--json]
```

### Examples
```bash
# Shadowless background window capture + Vision OCR (zero focus theft)
macaxctl capture --app "Chromium Farm 001" --ocr --boxes --json

# Strictly zero-focus by default (refuses browser OCR fallback cleanly with exit 4)
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --json

# Explicit fallback: L0 AXPress first -> state-diff verify -> L2 momentary restore fallback
macaxctl click --app "Telegram" --ocr-text "Advanced" --focus fallback --json

# Background menu navigation (avoids popping open parent menu dropdowns)
macaxctl menu --app "Telegram" --path "Telegram>Preferences..." --json

# Scroll inside a pane (zero-focus postToPid first, or --focus fallback for Qt/Web)
macaxctl scroll --app "Telegram" --dy -12 --repeat 6 --x 1280 --y 650 --focus fallback --json

# UTF-8 paste with multi-type clipboard preservation & immediate focus restoration
macaxctl paste --app "TextEdit" --text "Hello macaxctl 雙軌測試" --focus fallback --restore-clipboard --json
```

---

## Exit Codes

| Code | Name | Meaning |
| :--- | :--- | :--- |
| `0` | `OK` | Action/query succeeded (`method` and `focusRestored` reported in JSON) |
| `1` | `ERROR` | Invalid CLI arguments or target application not running |
| `2` | `NOT_FOUND` | Window, AX element, menu item, or OCR text not found |
| `3` | `PERMISSION_OR_CAPTURE` | Missing Screen Recording permission, `wait` timeout, or capture failure |
| `4` | `ACTION_FAILED` | Refused by default zero-focus (`never`), failed to acquire foreground, or blocked by hit-test |
| `11` | `LOCK_TIMEOUT` | Timed out acquiring `/tmp/macaxctl.focus.lock` |
| `12` | `USER_ACTIVE` | Aborted politely because user key/mouse activity (`< 0.8s`) or modifier was detected |
| `13` | `UNCERTAIN` | Action sent with `--no-auto-fallback` but no UI state change observed |
| `14` | `POLICY_BLOCKED` | Blocked forced-focus flags (`--force-focus`, `--no-restore-focus`, `--focus always`, `--mode cgevent`, `--activate`), `--read-only`, or sensitive bundle protection |
| `15` | `CONFIRMATION_REQUIRED` | Password field or destructive button requires `--safety-ack <token>` |

---

## Real-Machine Verification (`v1.1.0`, Intel `x86_64` macOS 15.7.3)

- **Forced-Focus Block & Policy Hardening (`Exit 14`)**: `--force-focus`, `--no-restore-focus`, `--focus always`, `--mode cgevent`, and `--activate` all exit with `14` (`POLICY_BLOCKED`); `scroll` and `wait --auto-press` respect `--read-only`; `--deny-bundle` overrides `--allow-bundle` while `--allow-bundle` enforces `.`-boundary allowlisting; `capture --full/--bounds` scans visible windows and blocks sensitive bundles; malformed `--x/--y` returns `Exit 1`.
- **RAII FocusGuard & Poll-Verified Restoration**: Restores cursor position, prior foreground app, and prior window with async-signal-safe `SIGINT`/`SIGTERM`/`SIGHUP` handling and polls `frontmostPid` before reporting `focusRestored: true`.
- **Telegram Desktop (`Qt`) & Chromium (`Chromium Farm 001..004`)**: Verified `scroll --focus fallback` restoring foreground to `Orca` (`focusRestored: true`), `key --key esc` via zero-focus `postToPid` (`focusRestored: false`), shadowless 1:1 `capture -o --ocr --boxes`, and `webllm-farm` (`farm_reauth_macaxctl.js`) alignment.

---

## Release Checksums (`v1.1.0`)

```text
813870301f5b694cbe13a2fa3584234972ff4d19abe9cd5cf92f4b9a01e06408  macaxctl-rs-v1.1.0-macos-x86_64        (581,280 bytes)
bd805fb2976e147d9c08eb9ff4ff861ceeee0bf9bf3332531331e469bb7e14fa  macaxctl-rs-v1.1.0-macos-x86_64.tar.gz (299,954 bytes)
```
See full list in [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt).

---

## License

MIT — see [LICENSE](LICENSE).

---

## Contributors & Acknowledgments

- **[obhasashare2024-namo](https://github.com/obhasashare2024-namo)** — Project Lead & Maintainer
- **Google Gemini & Anthropic Claude** — AI Engineering Collaborators (`Co-authored-by: Gemini`, `Co-authored-by: Claude`)
