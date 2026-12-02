# macaxctl

**外部依存ゼロ・純 Rust 単一バイナリの macOS UI 自動化 ＆ ローカル Vision OCR CLI（厳格 Zero-Focus デフォルト ＋ 明示 fallback 瞬間フォーカス復帰）**

[![Release](https://img.shields.io/badge/Release-v1.1.0-blue.svg)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20CoreGraphics%20%7C%20Vision-blueviolet.svg)](rust/src/main.rs)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 リリース (v1.1.0)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0) | [📂 リリース資産](packages/) | [🤖 Agent スキル](skills/macaxctl/SKILL.md)

---

## 🇯🇵 日本語ドキュメント (Japanese)

### 🚀 概要

`macaxctl`（旧称 `mac-axocr`）は、外部クレート依存ゼロの **純 Rust 単一バイナリ（`rust/src/main.rs` ➔ `macaxctl`）** として統一された macOS デスクトップ・Qt・Electron・Chromium UI 自動化ツールです（従来の Swift ソースは `Sources/` にアーカイブされています）。

デフォルトは **一切フォーカスを奪わない厳格 Zero-Focus（`--focus never`）** で動作し、強制フォーカス奪取や復帰バイパス（`--force-focus`、`--no-restore-focus`、`--focus always`、`--mode cgevent`、`--activate`）はエントリポイントで Exit `14`（`POLICY_BLOCKED`）によりハードブロックされます。明示的に `--focus fallback` / `--allow-focus-fallback`（互換エイリアス `--focus auto`）を指定した場合のみ、L0/L1 失敗後に **瞬間フォーカス取得＆強制即時復元（L2）** へフォールバックします：

```mermaid
flowchart TD
    A["CLI コマンド (click / key / paste / menu / scroll / capture)"] --> G0{"禁止フラグあり?"}
    G0 -- "--force-focus / --no-restore-focus / --focus always / --mode cgevent / --activate" --> X["Exit 14 (POLICY_BLOCKED)"]
    G0 -- "許可" --> B{"フォーカス戦略"}
    B -- "デフォルト / --focus never / --no-activate" --> C["L0 / L1 厳格ゼロフォーカス実行"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / screencapture -o"]
    D --> E{"成功 / 状態変化あり?"}
    E -- "はい" --> F["完了 (focusRestored: false)"]
    E -- "いいえ (デフォルト never)" --> F4["Exit 4 / Exit 2 (フォーカス奪取拒否)"]
    B -- "--focus fallback / --allow-focus-fallback" --> C2["まず L0 / L1 ゼロフォーカスを実行"]
    C2 -- "成功" --> F
    C2 -- "いいえ (--no-auto-fallback 有効)" --> G["Exit 13 (UNCERTAIN - 二重クリック防止)"]
    C2 -- "いいえ (要素残存)" --> H["flock 排他ロック + ユーザー操作待機チェック (自己復元猶予付き)"]
    H --> I["prevApp + prevWindow + カーソル座標 + クリップボードをスナップショット"]
    I --> J["同一 Space 最前面化 / Space 切替 + 座標 Hit-Test"]
    J --> K["CGEvent クリック / スクロール / Cmd+V ペースト"]
    K --> L["シグナル安全な強制即座復元 (カーソル -> 元アプリ -> 元ウィンドウ)"]
```

---

### 🧩 主な機能と安全設計

1. **厳格ゼロフォーカスデフォルト（L0 / L1）**：
   - **影なし単一ウィンドウ撮影（`screencapture -o -l <windowId>`）**：`-o` によりウィンドウのドロップシャドウを除外し、`status` の論理ウィンドウ矩形と PNG ピクセルサイズを 1:1 で一致させます。
   - **状態差分検証（`AXSnapshot`）**：`AXPress` 実行前後にウィンドウタイトル・要素属性・サブツリーハッシュを比較し、偽陽性を排除します。
   - **バックグラウンドキー・スクロール送信（`CGEventPostToPid`）**：`.privateState`・`localEventsSuppressionInterval = 0.0` で `key`（`comma` / `pagedown` / `home` / `end` 等対応）・`scroll`（`CGEventCreateScrollWheelEvent2`）を送出します。
   - **非展開メニューバー操作**：`menu` は既存の `AXChildren` を直接辿り、末端 `AXMenuItem` にのみ `AXPress` を送ることでドロップダウン残留を防止します。

2. **明示フォールバック時のみの瞬間フォーカス復帰（L2 Fallback）**：
   - **`flock` 排他ロック**：`/tmp/macaxctl.focus.lock`（タイムアウト時 Exit `11`）で同時競合を防止します。
   - **ユーザー操作回避（自己復元猶予付き）**：`CGEventSourceSecondsSinceLastEventType`（`< 0.8s`）および修飾キー押下中は Exit `12`（`USER_ACTIVE`）で譲歩します（上書き不可）。また直前の本ツール自身によるカーソル復元（`< 1.5s` かつ `4px` 以内、キー入力なし）を `/tmp/macaxctl.self_hid` で識別し、連続操作での誤停止を防ぎます。
   - **座標 Hit-Test ＆ 強制復元**：送出前に最前面 PID を検証し、`SIGINT`/`SIGTERM`/`SIGHUP` ハンドラと `/tmp/macaxctl.restore.json` によりカーソル・元アプリ・元ウィンドウ・全型クリップボードを必ず復元します。

3. **インプロセス Apple Vision OCR ＋ `doctor` / `scroll` / ポリシーガード**：
   - `VNRecognizeTextRequest`（`zh-Hant` / `zh-Hans` / `en-US` / `ja-JP`）、`doctor`、ウィンドウ相対 `--nx/--ny`、`--read-only` / `--safety-guard` / `--audit-log`、`postState` を内蔵しています。

---

### 🛠️ ビルドとインストール（純 Rust 単一バイナリ）

```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
./scripts/build.sh
# 純 Rust バイナリを ~/.local/bin/macaxctl へインストール
./scripts/install.sh
```

---

### 📖 CLI 使用例

```bash
# フォーカスを奪わずに影なしで単一ウィンドウを撮影 + Vision OCR
macaxctl capture --app "Chromium Farm 001" --ocr --boxes --json

# デフォルト厳格非奪焦（ブラウザ OCR クリック等は Exit 4 で安全拒否）
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --json

# 明示フォールバック：L0/L1 優先、失敗時のみ瞬間フォーカス復帰
macaxctl click --app "Telegram" --ocr-text "Advanced" --focus fallback --json

# スクロール操作（Qt/Web で必要な場合のみ --focus fallback）
macaxctl scroll --app "Telegram" --dy -12 --repeat 6 --x 1280 --y 650 --focus fallback --json

# メニューバー操作（親メニューを開かず直接末端を実行）
macaxctl menu --app "Telegram" --path "Telegram>Preferences..." --json
```

---

### 🚦 終了コード一覧

| コード | 名称 | 説明 |
| :--- | :--- | :--- |
| `0` | `OK` | 成功（JSON 内に `method` と `focusRestored` を出力） |
| `1` | `ERROR` | 引数エラーまたは対象アプリ未起動 |
| `2` | `NOT_FOUND` | ウィンドウ・AX 要素・メニュー項目・OCR テキスト未検出 |
| `3` | `PERMISSION_OR_CAPTURE` | 画面収録権限不足、`wait` タイムアウト、またはキャプチャ失敗 |
| `4` | `ACTION_FAILED` | デフォルト非奪焦による拒否、前面化失敗、または Hit-Test 遮蔽 |
| `11` | `LOCK_TIMEOUT` | `/tmp/macaxctl.focus.lock` 取得タイムアウト |
| `12` | `USER_ACTIVE` | ユーザー入力中のため競合を回避して中断 |
| `13` | `UNCERTAIN` | `--no-auto-fallback` 有効時に状態変化を検出できず中断 |
| `14` | `POLICY_BLOCKED` | 強制フォーカス禁止フラグ（`--force-focus` 等）・`--read-only`・保護バンドルによる遮断 |
| `15` | `CONFIRMATION_REQUIRED` | パスワード欄や破壊的操作に `--safety-ack <token>` が必要 |

---

### 🔐 `v1.1.0` リリースチェックサム（SHA256SUMS）

`v1.1.0` では RAII `FocusGuard`、シグナル安全な復元、`frontmostPid` ポーリング検証、`CFGetTypeID` 型ガード、`--read-only` / `--deny-bundle` / `--allow-bundle` / `--full` 画面保護を強化しています。

```text
813870301f5b694cbe13a2fa3584234972ff4d19abe9cd5cf92f4b9a01e06408  macaxctl-rs-v1.1.0-macos-x86_64        (581,280 bytes)
bd805fb2976e147d9c08eb9ff4ff861ceeee0bf9bf3332531331e469bb7e14fa  macaxctl-rs-v1.1.0-macos-x86_64.tar.gz (299,954 bytes)
```
完全な一覧は [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt) をご参照ください。

---

### 📜 ライセンス

MIT License — [LICENSE](LICENSE) をご覧ください。
