# macaxctl

**零遠端依賴、純 Rust 單一原生二進制的 macOS UI 自動化與本地 Vision OCR 命令列工具（預設嚴格非奪焦 ＋ 顯式 fallback 瞬間奪焦即時歸還雙軌架構）**

[![Release](https://img.shields.io/badge/Release-v1.1.0-blue.svg)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20CoreGraphics%20%7C%20Vision-blueviolet.svg)](rust/src/main.rs)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 線上發行 (v1.1.0)](https://github.com/obhasashare2024-namo/macaxctl/releases/tag/v1.1.0) | [📂 發行套件](packages/) | [🤖 Agent 技能檔](skills/macaxctl/SKILL.md)

---

## 🇹🇼 繁體中文說明 (Traditional Chinese)

### 🚀 專案定位與設計理念

`macaxctl`（前身為 `mac-axocr`）現已統一為 **零外部 Crate 純 Rust 單一執行檔（`rust/src/main.rs` ➔ `macaxctl`）**，專為 AI Agent 與本機自動化腳本打造，**零遠端 LLM 呼叫**、**零第三方編譯依賴**，且**不使用會隨 macOS 小改版斷裂的 SkyLight 私有 SPI**（歷史 Swift 實作僅封存於 `Sources/`）。

針對背景自動化不可誤搶焦點的鐵則，`macaxctl` 預設一律採用 **嚴格非奪焦（Zero-Focus Default / `--focus never`）**，並在程式入口硬性禁用任何強制奪焦與跳過歸還的旗標（`--force-focus`、`--no-restore-focus`、`--focus always`、`--mode cgevent`、`--activate` 一律回傳 Exit `14` 攔截）；只有顯式帶入 **`--focus fallback`** 或 **`--allow-focus-fallback`**（相容 `--focus auto`）時，才會在 L0/L1 無效後進入 **L2 瞬間奪焦並強制立刻歸還**：

```mermaid
flowchart TD
    A["CLI 指令 (click / key / paste / menu / scroll / capture)"] --> G0{"含禁用強制奪焦旗標?"}
    G0 -- "--force-focus / --no-restore-focus / --focus always / --mode cgevent / --activate" --> X["Exit 14 (POLICY_BLOCKED)"]
    G0 -- "通過" --> B{"焦點策略"}
    B -- "預設 / --focus never / --no-activate" --> C["L0 / L1 嚴格非奪焦執行"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / screencapture -o"]
    D --> E{"執行成功 / 狀態已改變?"}
    E -- "是" --> F["完成 (focusRestored: false)"]
    E -- "否 (預設 never 模式)" --> F4["Exit 4 / Exit 2 (拒絕奪焦)"]
    B -- "--focus fallback / --allow-focus-fallback" --> C2["先嘗試 L0 / L1 零奪焦"]
    C2 -- "成功" --> F
    C2 -- "否且開啟 --no-auto-fallback" --> G["Exit 13 (UNCERTAIN - 防止非冪等連按)"]
    C2 -- "否且目標仍在" --> H["取得 flock 鎖 + 使用者閒置檢查 (< 0.8s，含自我歸還寬限)"]
    H --> I["快照 prevApp + prevWindow + 鼠標座標 + 全型別剪貼簿"]
    I --> J["同 Space 拉起 / 跨 Space 喚起 + 座標 Hit-Test"]
    J --> K["CGEvent 點擊 / 滾輪捲動 / Cmd+V 貼上"]
    K --> L["強制信號安全即時歸還 (鼠標 -> 原 App -> 原視窗)"]
```

---

### 🧩 核心技術架構

1. **預設嚴格非奪焦路徑（L0 / L1）**：
   - **背景無焦點去陰影單窗截圖（`screencapture -o -l <windowId>`）**：透過 `-o` 去除 macOS 視窗陰影，確保擷取出的 PNG 像素尺寸與 `status` 回報的邏輯視窗框 **1:1 完全吻合**，消除 `--boxes` OCR 與座標計算偏移。
   - **`AXPress` 假成功防護（`AXSnapshot`）**：同時開啟 `AXEnhancedUserInterface` 與 `AXManualAccessibility`，點擊前先快照目標屬性與視窗子樹文字雜湊，送出 `kAXPressAction` 後以 80ms 間隔輪詢（最長 0.65s），確認畫面或元素真實變化才回報成功。
   - **背景送鍵與滾輪捲動（`CGEventPostToPid`）**：建立 `.privateState` 事件源並將 `localEventsSuppressionInterval` 設為 `0.0`，支援 `key`（含 `comma` / `pagedown` / `home` / `end` 等完整按鍵）、`click --x/--y` 與 `scroll`（`CGEventCreateScrollWheelEvent2`），絕不卡住用戶真實輸入。
   - **防卡死系統選單列遍歷**：`menu --path "Telegram>Preferences..."` 先直接讀取現有 `AXChildren`，僅對最終葉節點執行 `AXPress`，避免在背景彈開 AppKit 下拉選單造成視窗卡死。

2. **顯式 Fallback 瞬間奪焦與強制立刻歸還（L2 Fallback）**：
   - **全域互斥鎖（`flock`）**：透過 `/tmp/macaxctl.focus.lock`（5 秒逾時回 `Exit 11`）防止多條背景 Agent 同時搶焦點互相覆蓋。
   - **人類操作避讓（含連續歸還防誤判）**：奪焦前固定檢查 `CGEventSourceSecondsSinceLastEventType`（< `0.8s`）與修飾鍵狀態（`Cmd`/`Shift`/`Opt`/`Ctrl`），用戶操作中一律回傳 `Exit 12` 退讓（無任何強制覆寫旗標）。同時於歸還後紀錄 `/tmp/macaxctl.self_hid`，若在 `<1.5s` 內無鍵盤與修飾鍵輸入且鼠標仍在歸還座標 `4px` 內，不將自身 `CGWarpMouseCursorPosition` 誤判為人類移動。
   - **最上層視窗 Hit-Test**：送出滑鼠或滾輪 `CGEvent` 前以 `CGWindowListCopyWindowInfo` 檢查座標最上層視窗 PID 是否確屬目標 App，杜絕誤點遮擋視窗。
   - **強制完整現場還原**：攔截 `SIGINT`/`SIGTERM`/`SIGHUP` 並落地 `/tmp/macaxctl.restore.json` 跨行程自癒；還原順序固定為：**① 游標位置與重新關聯 ➔ ② 原 App 與精準原視窗（`kAXRaiseAction`） ➔ ③ 比對 `changeCount` 還原全型別 `NSPasteboardItem`**。

3. **內建 Apple Vision OCR、滾動與三態安全門禁**：
   - 進程內呼叫 `VNRecognizeTextRequest`（`zh-Hant`、`zh-Hans`、`en-US`、`ja-JP`），支援 `--nx/--ny` 視窗比例座標、`doctor` 健檢、`scroll`、`--read-only` / `--safety-guard` / `--audit-log` 及 `postState` 回執。

---

### 🛠️ 編譯與安裝（純 Rust 唯一本機版）

| 項目 | 原始碼 | 依賴 | 產物大小（`x86_64` Release） |
| :--- | :--- | :--- | :--- |
| **純 Rust 版（`macaxctl`）** | `rust/src/main.rs` | 零外部 Crate（`std` ＋ macOS 系統框架 FFI） | `~555 KB`（`opt-level=3, lto=true, strip=true`） |

#### 一鍵編譯安裝
```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
./scripts/build.sh
# 安裝純 Rust 二進制至 ~/.local/bin/macaxctl
./scripts/install.sh
```

---

### 📖 指令與範例

```bash
# 1. 背景無焦點去陰影截取單窗並跑本地 Vision OCR
macaxctl capture --app "Chromium Farm 001" --ocr --boxes --json

# 2. 預設嚴格非奪焦點擊（瀏覽器未支援背景點擊時回 Exit 4 拒絕搶焦）
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --json

# 3. 顯式允許 fallback：先試 L0/L1 非奪焦，失敗才瞬間奪焦點擊並立刻歸還
macaxctl click --app "Telegram" --ocr-text "Advanced" --focus fallback --json

# 4. 滾輪捲動（預設 postToPid 零奪焦；Qt/Web 需互動時加 --focus fallback）
macaxctl scroll --app "Telegram" --dy -12 --repeat 6 --x 1280 --y 650 --focus fallback --json

# 5. 系統選單列導航（背景觸發葉節點，不彈卡死選單）
macaxctl menu --app "Telegram" --path "Telegram>Preferences..." --json

# 6. 中文 / Emoji 剪貼簿安全貼上（顯式 fallback 時強制備份並歸還原視窗）
macaxctl paste --app "TextEdit" --text "你好 macaxctl 雙軌測試" --focus fallback --restore-clipboard --json
```

---

### 🚦 退出碼規範

| 退出碼 | 識別名稱 | 說明 |
| :--- | :--- | :--- |
| `0` | `OK` | 執行成功（JSON 內含 `method` 與 `focusRestored`） |
| `1` | `ERROR` | 參數錯誤或找不到運行中目標 App |
| `2` | `NOT_FOUND` | 視窗、AX 元素、選單路徑或 OCR 文字未找到 |
| `3` | `PERMISSION_OR_CAPTURE` | 缺少螢幕錄製權限、`wait` 逾時或截圖失敗 |
| `4` | `ACTION_FAILED` | 預設非奪焦模式拒絕搶焦、未能取得前景焦點、或座標被他窗遮蔽 |
| `11` | `LOCK_TIMEOUT` | 等待 `/tmp/macaxctl.focus.lock` 互斥鎖逾時 |
| `12` | `USER_ACTIVE` | 偵測到使用者正在鍵入/移動滑鼠或按住修飾鍵，主動避讓 |
| `13` | `UNCERTAIN` | 開啟 `--no-auto-fallback` 時送出動作但未觀測到 UI 變化 |
| `14` | `POLICY_BLOCKED` | 命中禁用強制奪焦旗標（`--force-focus` / `--no-restore-focus` / `--focus always` / `--mode cgevent` / `--activate`）、`--read-only` 或敏感 Bundle 防護 |
| `15` | `CONFIRMATION_REQUIRED` | 密碼框或高風險按鈕需要 `--safety-ack <token>` |

---

### 📊 Intel `x86_64` macOS 15.7.3 實機驗證記錄（`v1.1.0`）

- **禁用強制奪焦與策略門禁（`Exit 14`）**：`--force-focus`、`--no-restore-focus`、`--focus always`、`--mode cgevent`、`--activate` 全部正確攔截回傳 `Exit 14`；`scroll` 與 `wait --auto-press` 受 `--read-only` 保護；`--deny-bundle` 優先於 `--allow-bundle` 且白名單以 `.` 邊界比對；`capture --full/--bounds` 偵測螢幕可見敏感視窗即阻斷；畸形 `--x/--y` 回傳 `Exit 1`。
- **RAII `FocusGuard` 與焦點歸還輪詢驗證**：全面加入 `CFGetTypeID` 型別防護、async-signal-safe 還原與真實 `frontmostPid` 輪詢驗證後才回報 `focusRestored: true`。
- **Telegram Desktop（Qt）＆ Chromium（`Chromium Farm 001..004`）**：實測 `scroll --focus fallback` 正確捲動並將前景歸還 `Orca`（`focusRestored: true`）、`key --key esc` 純背景 `postToPid`（`focusRestored: false`）、去陰影背景 `capture -o --ocr --boxes` 與 `webllm-farm`（`farm_reauth_macaxctl.js`）整合通過。

---

### 🔐 `v1.1.0` 二進位檔校驗碼（SHA256SUMS）

```text
813870301f5b694cbe13a2fa3584234972ff4d19abe9cd5cf92f4b9a01e06408  macaxctl-rs-v1.1.0-macos-x86_64        (581,280 bytes)
bd805fb2976e147d9c08eb9ff4ff861ceeee0bf9bf3332531331e469bb7e14fa  macaxctl-rs-v1.1.0-macos-x86_64.tar.gz (299,954 bytes)
```
完整清單見 [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt)。

---

### 📜 授權條款

採用 MIT License 開源，詳見 [LICENSE](LICENSE)。
