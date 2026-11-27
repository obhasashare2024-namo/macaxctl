# macaxctl

**外部依存ゼロ・単一バイナリの macOS UI 自動化 ＆ ローカル Vision OCR CLI（Zero-Focus 優先 ＋ 瞬間フォーカス復帰フォールバック）**

[![Release](https://img.shields.io/badge/Release-v1.0.0-blue.svg)](packages/)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20ScreenCaptureKit%20%7C%20Vision-blueviolet.svg)](Sources/macaxctl/main.swift)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 リリース資産](packages/) | [🤖 Agent スキル](skills/macaxctl/SKILL.md)

---

## 🇯🇵 日本語ドキュメント (Japanese)

### 🚀 概要

`macaxctl`（旧称 `mac-axocr`）は、単一ファイル **Swift 版（`Sources/macaxctl/main.swift`）** と外部クレート依存ゼロの **純 Rust 版（`rust/src/main.rs` ➔ `macaxctl-rs`）** の2エディションを提供し、リモート LLM やサードパーティ依存関係、あるいは macOS のマイナーアップデートで壊れやすい非公開 SkyLight SPI を一切使わずに動作する macOS デスクトップ・Chromium・Electron UI 自動化ツールです。

デフォルトでは **フォーカスを一切奪わない（Zero-Focus First）** 経路で実行し、Chromium の `AXWebArea` や保護されたフォーム等でバックグラウンド操作が有効に働かない場合のみ、**瞬間的にフォーカスを取得して操作後に即座に元のアプリ・ウィンドウ・カーソルへ復元する（Momentary Restore-Focus Fallback）** デュアルパス構成を採用しています。

```mermaid
flowchart TD
    A["CLI コマンド (click / key / paste / menu / capture)"] --> B{"フォーカス戦略"}
    B -- "--focus auto (デフォルト)" --> C["L0 / L1 ゼロフォーカス実行"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / ScreenCaptureKit"]
    D --> E{"AXSnapshot 前後差分で成功確認?"}
    E -- "はい (状態変化または要素消失)" --> F["完了 (focusRestored: false)"]
    E -- "いいえ (--no-auto-fallback 有効)" --> G["Exit 13 (UNCERTAIN - 二重クリック防止)"]
    E -- "いいえ (要素残存)" --> H["flock 排他ロック + ユーザー操作待機チェック"]
    B -- "--focus never / --no-activate" --> C
    B -- "--focus always / --mode cgevent" --> H
    H --> I["prevApp + prevWindow + カーソル座標 + クリップボードをスナップショット"]
    I --> J["同一 Space 最前面化 / Space 切替 + 座標 Hit-Test"]
    J --> K["CGEvent クリック / Cmd+V ペースト"]
    K --> L["defer / シグナル安全な即座復元 (カーソル -> 元アプリ -> 元ウィンドウ)"]
```

---

### 🧩 主な機能と安全設計

1. **ゼロフォーカス優先実行（L0 / L1）**：
   - **`ScreenCaptureKit` バックグラウンド単一ウィンドウ取得**：`SCScreenshotManager.captureImage` を `RunLoop.main` スライス（15ms 刻み・3 秒タイムアウト）で呼び出し、他ウィンドウに隠れたウィンドウでもフォーカスを奪わずにキャプチャします。16×16 サンプリングで黒画面／未許可状態を検出し、失敗時は `screencapture -l` へ自動フォールバックします。
   - **状態差分検証（`AXSnapshot`）**：`AXPress` 実行前後にウィンドウタイトル・要素属性・サブツリーハッシュを比較し、Chromium での「`.success` を返すが画面が反応しない」偽陽性を排除します。
   - **バックグラウンドキー送信（`CGEvent.postToPid`）**：`.privateState` かつ `localEventsSuppressionInterval = 0.0` を設定し、ユーザーのリアルな入力が 250ms ブロックされる問題を防止します。
   - **複数ウィンドウ・メニューバー操作**：`--scope window|all|menubar` および `menu --path` により、省略記号（`...` / `…` / `⋯`）の違いを吸収しながらメニュー項目を実行します。

2. **瞬間フォーカス取得 ＆ 即座復元フォールバック（L2）**：
   - **`flock` 排他ロック**：`/tmp/macaxctl.focus.lock` により複数エージェントの同時フォーカス競合を防止します（タイムアウト時 Exit `11`）。
   - **ユーザー操作回避**：`CGEventSource.secondsSinceLastEventType`（`< 0.8s`）および修飾キー押下中は Exit `12`（`USER_ACTIVE`）で譲歩します（`--force-focus` で明示上書き可）。
   - **座標 Hit-Test ＆ 即座復元**：送出前に `CGWindowListCopyWindowInfo` で最前面ウィンドウ PID を検証し、`defer`・`SIGINT`/`SIGTERM`/`SIGHUP`・状態ファイル自己修復によりカーソル座標・元アプリ・元の個別ウィンドウ（`kAXRaiseAction`）・全 MIME タイプのクリップボード（`changeCount` 検証付き）を即座に復元します。

3. **インプロセス Apple Vision OCR ＋ 座標クリックフォールバック**：
   - `VNRecognizeTextRequest`（`zh-Hant` / `zh-Hans` / `en-US` / `ja-JP`）を内蔵し、`--boxes` や `--ocr-text` / `--fallback-ocr` で検出テキストの画面論理座標を直接クリックできます（ブラウザのタブバー除外 `max(95, winY + 70)` 対応）。

---

### 🛠️ ビルドとインストール（Swift ＋ 純 Rust 両対応）

| エディション | ソースコード | 依存関係 | バイナリサイズ (`x86_64` Release) | バックグラウンド取得 |
| :--- | :--- | :--- | :--- | :--- |
| **Swift 版 (`macaxctl`)** | `Sources/macaxctl/main.swift` | macOS 標準フレームワークのみ (`swiftc -O`) | `418 KB` | `ScreenCaptureKit` (`SCScreenshotManager`) ➔ `screencapture -l` + `Vision` |
| **Rust 版 (`macaxctl-rs`)** | `rust/src/main.rs` | 外部クレート 0 (`std` + macOS フレームワーク FFI) | `523 KB` (`opt-level=3, lto=true, strip=true`) | `screencapture -l` + インプロセス `VNRecognizeTextRequest` |

```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
# cargo が存在する場合は Swift / Rust 両方をビルド・インストール
./scripts/build.sh
./scripts/install.sh
```

個別にビルドする場合：
```bash
# Swift Package Manager
swift build -c release

# 純 Rust 版（外部クレート依存なし）
cargo build --release --manifest-path rust/Cargo.toml
```

---

### 📖 CLI 使用例

```bash
# フォーカスを奪わずにバックグラウンド Chromium ウィンドウを撮影 + Vision OCR
macaxctl capture --app "Chromium Farm 001" --ocr --json

# L0 AXPress を優先し、無反応かつ要素残存時のみ L2 瞬間フォーカス復帰を実行
macaxctl click --app "Chromium Farm 001" --title "Retry" --fallback-ocr --json

# フォーカス取得を厳禁する（ブラウザ OCR クリックが必要な場合は Exit 4 で安全拒否）
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --focus never --json

# メニューバー操作（省略記号差異自動吸収）
macaxctl menu --app "TextEdit" --path "File>New" --json

# クリップボード全型バックアップ＋即座フォーカス復元付きペースト
macaxctl paste --app "TextEdit" --text "macaxctl テスト完了" --restore-clipboard --json
```

---

### 🚦 終了コード一覧

| コード | 名称 | 説明 |
| :--- | :--- | :--- |
| `0` | `OK` | 成功（JSON 内に `method` と `focusRestored` を出力） |
| `1` | `ERROR` | 引数エラーまたは対象アプリ未起動 |
| `2` | `NOT_FOUND` | ウィンドウ・AX 要素・メニュー項目・OCR テキスト未検出 |
| `3` | `PERMISSION_OR_CAPTURE` | 画面収録権限不足、`wait` タイムアウト、またはキャプチャ失敗 |
| `4` | `ACTION_FAILED` | 前面化失敗、`--focus never` による拒否、または Hit-Test 遮蔽 |
| `11` | `LOCK_TIMEOUT` | `/tmp/macaxctl.focus.lock` 取得タイムアウト |
| `12` | `USER_ACTIVE` | ユーザー入力中のため競合を回避して中断 |
| `13` | `UNCERTAIN` | `--no-auto-fallback` 有効時に状態変化を検出できず中断 |

---

### 🔐 リリースチェックサム (`SHA256SUMS.txt`)

```text
5b04717554a09e1d4f3dc32b51315457160a7bc70f9983f52c7f35a2c1549b0b  macaxctl-v1.0.0-macos-x86_64
da9a369541c11095a5a283dca46ebada01aaa60ebedd671be53d4c84e7b03efc  macaxctl-v1.0.0-macos-x86_64.tar.gz
293a1da3d7ab8754d2bf04f992418527c13e6e346dd1878bce89732279f6d245  macaxctl-rs-v1.0.0-macos-x86_64
9c8147090195244361463f0067a427db41d014164b061afa08e5f2c238391a74  macaxctl-rs-v1.0.0-macos-x86_64.tar.gz
```

詳細は [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt) を参照してください。

---

### 📜 ライセンス

MIT License — [LICENSE](LICENSE) をご覧ください。
