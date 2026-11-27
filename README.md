# macaxctl

**Zero-Dependency Single-Binary macOS UI Automation & Local Vision OCR CLI (`Zero-Focus First + Momentary Restore-Focus Fallback`)**

[![Release](https://img.shields.io/badge/Release-v1.0.0-blue.svg)](packages/)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20ScreenCaptureKit%20%7C%20Vision-blueviolet.svg)](Sources/macaxctl/main.swift)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 Release Packages](packages/) | [🤖 Agent Skill](skills/macaxctl/SKILL.md)

---

## Overview

`macaxctl` (evolved from `mac-axocr`) is a standalone, single-file Swift CLI tool for deterministic macOS desktop, Electron, Catalyst, and Chromium UI automation with **zero remote LLM calls**, **zero third-party runtime dependencies**, and **no private SkyLight SPIs**.

Unlike pure pixel-clicking wrappers or heavy MCP agent frameworks, `macaxctl` implements a **Zero-Focus First** execution ladder with an automatic **Momentary Focus-Steal + Immediate Restore Fallback**:

```mermaid
flowchart TD
    A["CLI Command (click / key / paste / menu / capture)"] --> B{"Focus Mode"}
    B -- "--focus auto (Default)" --> C["L0 / L1 Zero-Focus Execution"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / ScreenCaptureKit"]
    D --> E{"AXSnapshot Diff Verified?"}
    E -- "Yes (Changed or Target Gone)" --> F["Done (focusRestored: false)"]
    E -- "No and --no-auto-fallback" --> G["Exit 13 (UNCERTAIN - Prevent Double-Click)"]
    E -- "No and Target Still Present" --> H["Acquire flock + Human Idle Check (< 0.8s)"]
    B -- "--focus never / --no-activate" --> C
    B -- "--focus always / --mode cgevent" --> H
    H --> I["Snapshot prevApp + prevWindow + prevMouseLoc + Pasteboard"]
    I --> J["Same-Space Raise / Cross-Space Activate + Hit-Test"]
    J --> K["CGEvent Click / Cmd+V Paste + Verify"]
    K --> L["defer / Signal-Safe Immediate Restore (Cursor -> prevApp -> prevWindow)"]
```

---

## Core Capabilities

1. **Zero-Focus Default (`--focus auto`)**:
   - **Background Window Capture (`ScreenCaptureKit`)**: `capture` prefers `SCScreenshotManager.captureImage` via a non-blocking `RunLoop.main` pump (`3.0s` timeout) with 16×16 pixel non-blank sampling and automatic fallback to `/usr/sbin/screencapture -l <windowId>`—capturing occluded Chromium/desktop windows without stealing foreground focus.
   - **Native `AXPress` + State-Diff Verification (`AXSnapshot`)**: Before triggering `kAXPressAction`, snapshots window title, element `AXValue`/`AXEnabled`/`AXFocused`, and subtree text digest, then polls (`80ms` steps up to `0.65s`) to verify real UI state changes and prevent silent false positives on Chromium `AXWebArea` / Electron buttons.
   - **Background Keyboard Delivery (`CGEvent.postToPid`)**: Uses a `.privateState` `CGEventSource` with `localEventsSuppressionInterval = 0.0` so macOS never freezes the user's real keyboard/mouse input for 250ms.
   - **Multi-Window & Menu Bar Traversal**: `--scope window|all|menubar` and `menu --path "App>Settings..."` traverse full window lists, modal sheets, and `AXMenuBar` hierarchies (normalizing ASCII `...`, `…`, and macOS CJK `⋯` ellipses).
2. **Momentary Focus-Steal + Immediate Restore Fallback (`L2`)**:
   - **Concurrency Lock**: Global `flock` at `/tmp/macaxctl.focus.lock` (`5s` timeout, exit `11`) serializes concurrent focus/cursor/clipboard actions.
   - **Human Input Yielding**: Checks `CGEventSource.secondsSinceLastEventType` (`< 0.8s`) and active modifiers (`Cmd/Shift/Opt/Ctrl`); immediately yields with exit `12` (`USER_ACTIVE`) unless `--force-focus` is passed.
   - **Top-Window Hit-Test**: Verifies via `CGWindowListCopyWindowInfo` that the target screen point `(x, y)` is owned by the target PID before dispatching `CGEvent` mouse clicks.
   - **Atomic Snapshot & Signal-Safe Restoration**: Records mouse location, frontmost app PID, exact focused `AXWindow`, and full multi-type `NSPasteboardItem` contents (checking `changeCount` before restoring). Restores cursor (`CGWarpMouseCursorPosition` + `CGAssociateMouseAndMouseCursorPosition(1)`), previous app, and exact window (`kAXRaiseAction`) via `defer`, `SIGINT`/`SIGTERM`/`SIGHUP` handlers, and `/tmp/macaxctl.restore.json` self-healing.
3. **In-Process Apple Vision OCR + Coordinate Fallback**:
   - Runs `VNRecognizeTextRequest` (`zh-Hant`, `zh-Hans`, `en-US`, `ja-JP`) natively in-process and converts normalized bounding boxes into macOS logical screen points (`--boxes`, `--ocr-text`, `--fallback-ocr`), respecting browser tab-bar exclusion (`minY >= max(95, winY + 70)`).

---

## Build & Install

### Requirements
- macOS 14.0+ (verified on **Intel x86_64 macOS 15.7.3 Sequoia**, Apple Swift 6.2.3)
- Xcode Command Line Tools (`swiftc`)
- Accessibility (`AXIsProcessTrusted`) and Screen Recording permissions granted to the invoking terminal/runner

### Quick Build (`swiftc -O`, Recommended Zero-Dependency Single Binary)
```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
./scripts/build.sh
# Install to ~/.local/bin/macaxctl
./scripts/install.sh
```

Or via Swift Package Manager:
```bash
swift build -c release
```

---

## CLI Reference

```text
macaxctl status  [--app <AppName>] [--all-spaces] [--json]
macaxctl tree    --app <AppName> [--role AXButton,AXLink,AXStaticText,AXTextField] [--query <text>] [--min-y <px>] [--max-depth <n>] [--scope window|all|menubar] [--activate] [--json]
macaxctl click   (--app <AppName> (--title <text> | --ocr-text <text>) [--contains] [--last] [--index <n>] [--role AXButton,AXLink] [--mode auto|ax|cgevent] [--focus auto|never|always] [--no-restore-focus] [--no-auto-fallback] [--force-focus] [--fallback-ocr] [--expect-appear <t>] [--expect-disappear <t>] [--min-y <px>] [--scope window|all|menubar] | --x <x> --y <y> [--app <AppName>] [--no-restore-focus] [--force-focus]) [--json]
macaxctl key     --app <AppName> --key <r|enter|esc|...> [--cmd] [--shift] [--opt] [--ctrl] [--focus auto|never|always] [--no-restore-focus] [--force-focus] [--json]
macaxctl paste   --app <AppName> (--text <str> | --stdin) [--title <inputTitle> [--contains] [--last] [--role AXTextArea,AXTextField,AXButton] | --x <x> --y <y>] [--submit] [--restore-clipboard] [--concealed] [--focus auto|never|always] [--no-restore-focus] [--force-focus] [--json]
macaxctl menu    --app <AppName> --path "Menu>Item" [--delimiter ">"] [--focus auto|never|always] [--no-restore-focus] [--json]
macaxctl wait    --app <AppName> (--appear <text> | --disappear <text>) [--role AXButton,AXStaticText,AXLink,AXTextField,AXTextArea] [--scope window|all] [--contains] [--auto-press "Allow,Always Allow"] [--timeout 45] [--interval 2] [--tail 25] [--capture-out <pngPath>] [--activate] [--json]
macaxctl capture --app <AppName> [--out <pngPath>] [--ocr] [--boxes] [--bounds | --full] [--activate] [--json]
```

### Examples
```bash
# Background window capture + Vision OCR (zero focus theft via ScreenCaptureKit)
macaxctl capture --app "Chromium Farm 001" --ocr --json

# Click native or web button: L0 AXPress first -> state-diff verify -> L2 momentary restore fallback
macaxctl click --app "Chromium Farm 001" --title "Retry" --fallback-ocr --json

# Strictly zero-focus click (refuses browser HID fallback cleanly with exit 4)
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --focus never --json

# Background menu navigation across localized/ellipsis variants
macaxctl menu --app "TextEdit" --path "File>New" --json

# UTF-8 paste with multi-type clipboard preservation & immediate focus restoration
macaxctl paste --app "TextEdit" --text "Hello macaxctl 雙軌測試" --restore-clipboard --json
```

---

## Exit Codes

| Code | Name | Meaning |
| :--- | :--- | :--- |
| `0` | `OK` | Action/query succeeded (`method` and `focusRestored` reported in JSON) |
| `1` | `ERROR` | Invalid CLI arguments or target application not running |
| `2` | `NOT_FOUND` | Window, AX element, menu item, or OCR text not found |
| `3` | `PERMISSION_OR_CAPTURE` | Missing Screen Recording permission, `wait` timeout, or capture failure |
| `4` | `ACTION_FAILED` | Failed to acquire foreground, forbidden by `--focus never`, or blocked by hit-test |
| `11` | `LOCK_TIMEOUT` | Timed out acquiring `/tmp/macaxctl.focus.lock` |
| `12` | `USER_ACTIVE` | Aborted politely because user key/mouse activity (`< 0.8s`) or modifier was detected |
| `13` | `UNCERTAIN` | Action sent with `--no-auto-fallback` but no UI state change observed |

---

## Real-Machine Verification (Intel x86_64 macOS 15.7.3)

Tested across multiple application architectures while keeping foreground anchor `Orca` (`PID 26854`):
- **Chromium (`Chromium Farm 001`)**: `capture --ocr --json` succeeded behind foreground windows via `"method": "sck"` (`ScreenCaptureKit`), `Orca` never lost focus; `--focus never` on browser OCR click rejected focus theft cleanly with exit `4`.
- **Native AppKit (`TextEdit`)**: `menu` (`"method": "axmenu_nofocus"`), `click` modal dismiss (`"method": "axpress", "verified": "true"`), and `key --key q --cmd` (`"method": "postToPid"`) all ran with `focusRestored: false`; `paste` (`"method": "paste_restore"`) and explicit `--mode cgevent` (`"method": "cgevent_restore"`) restored both `Orca` foreground focus (`focusRestored: true`) and full multi-type clipboard contents.
- **Hybrid Catalyst / Electron (`Muse`)**: `tree --scope all`, `click` sidebar `AXButton` via `AXPress`, and `wait --appear` verified cleanly.

---

## Release Checksums (`v1.0.0`)

```text
5b04717554a09e1d4f3dc32b51315457160a7bc70f9983f52c7f35a2c1549b0b  macaxctl-v1.0.0-macos-x86_64
da9a369541c11095a5a283dca46ebada01aaa60ebedd671be53d4c84e7b03efc  macaxctl-v1.0.0-macos-x86_64.tar.gz
```

See [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt).

---

## License

MIT — see [LICENSE](LICENSE).
