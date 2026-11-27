# macaxctl

**零遠端依賴、單一原生二進制的 macOS UI 自動化與本地 Vision OCR 命令列工具（Zero-Focus 優先 ＋ 瞬間奪焦即時歸還雙軌架構）**

[![Release](https://img.shields.io/badge/Release-v1.0.0-blue.svg)](packages/)
[![Platform](https://img.shields.io/badge/macOS-14%2B%20%7C%2015%20Sequoia%20(Intel%20x86__64)-lightgrey.svg)](scripts/build.sh)
[![Frameworks](https://img.shields.io/badge/API-AXUIElement%20%7C%20ScreenCaptureKit%20%7C%20Vision-blueviolet.svg)](Sources/macaxctl/main.swift)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[🇺🇸 English](README.md) | [🇹🇼 繁體中文](README_zh.md) | [🇯🇵 日本語](README_ja.md) | [📦 發行套件](packages/) | [🤖 Agent 技能檔](skills/macaxctl/SKILL.md)

---

## 🇹🇼 繁體中文說明 (Traditional Chinese)

### 🚀 專案定位與設計理念

`macaxctl`（前身為 `mac-axocr`）同時提供 **單檔原生 Swift（`Sources/macaxctl/main.swift`）** 與 **零外部 Crate 純 Rust（`rust/src/main.rs` ➔ `macaxctl-rs`）** 雙版本實作，專為 AI Agent 與本機自動化腳本打造，**零遠端 LLM 呼叫**、**零第三方編譯依賴**，且**不使用會隨 macOS 小改版斷裂的 SkyLight 私有 SPI**。

針對 macOS 上傳統 UI 自動化「不是一直搶滑鼠焦點打斷人類工作，就是背景 `AXPress` 在 Chromium / Electron 假成功」的痛點，`macaxctl` 實作了一套 **預設不奪焦（Zero-Focus First）➔ 狀態不變才瞬間奪焦並立刻歸還（Momentary Restore-Focus Fallback）** 的雙軌引擎：

```mermaid
flowchart TD
    A["CLI 指令 (click / key / paste / menu / capture)"] --> B{"焦點策略"}
    B -- "--focus auto (預設)" --> C["L0 / L1 零奪焦優先執行"]
    C --> D["AXPress / AXMenuBar / AXValue / postToPid / ScreenCaptureKit"]
    D --> E{"AXSnapshot 前後差異驗證通過?"}
    E -- "是 (狀態已變或目標消失)" --> F["完成 (focusRestored: false)"]
    E -- "否且開啟 --no-auto-fallback" --> G["Exit 13 (UNCERTAIN - 防止非冪等連按)"]
    E -- "否且目標元素仍在" --> H["取得 flock 鎖 + 檢查使用者閒置 (>= 0.8s)"]
    B -- "--focus never / --no-activate" --> C
    B -- "--focus always / --mode cgevent" --> H
    H --> I["快照 prevApp + prevWindow + 鼠標座標 + 全型別剪貼簿"]
    I --> J["同 Space 單窗拉起 / 跨 Space 喚起 + 座標 Hit-Test"]
    J --> K["CGEvent 物理點擊 / Cmd+V 貼上"]
    K --> L["defer / 信號安全即時歸還 (鼠標 -> 原 App -> 原視窗)"]
```

---

### 🧩 核心技術架構

1. **預設零奪焦路徑（L0 / L1）**：
   - **背景無焦點單窗截圖（`ScreenCaptureKit`）**：`capture` 優先使用 `SCScreenshotManager.captureImage`，以背景 `Task` 搭配 `RunLoop.main` 15ms 切片泵浦（3 秒逾時）避免 CLI 主執行緒死鎖，並做 16×16 像素取樣防黑圖／未授權空圖，失敗自動降級 `/usr/sbin/screencapture -l <windowId>`。
   - **`AXPress` 假成功防護（`AXSnapshot`）**：同時開啟 `AXEnhancedUserInterface` 與 `AXManualAccessibility`，點擊前先快照目標屬性與視窗子樹文字雜湊，送出 `kAXPressAction` 後以 80ms 間隔輪詢（最長 0.65s），確認畫面或元素真實變化才回報成功；進入奪焦 fallback 前會重檢目標是否已消失，徹底避免重複點擊。
   - **背景送鍵（`CGEvent.postToPid`）**：建立 `.privateState` 事件源並將 `localEventsSuppressionInterval` 設為 `0.0`，避免 macOS 每次合成按鍵鎖住用戶真實輸入 250ms。
   - **多視窗與系統選單列遍歷**：`--scope window|all|menubar` 與 `menu --path "檔案>新增"` 支援跨視窗、Modal Sheet 與選單列操作，並自動相容 `...`、`…`（`U+2026`）與 macOS 中文版 `⋯`（`U+22EF`）省略號。

2. **瞬間奪焦與立刻歸還防護機制（L2 Fallback）**：
   - **全域互斥鎖（`flock`）**：透過 `/tmp/macaxctl.focus.lock`（5 秒逾時回 `Exit 11`）防止多條背景 Agent 同時搶焦點互相覆蓋還原目標。
   - **人類操作避讓**：奪焦前檢查 `CGEventSource.secondsSinceLastEventType`（< `0.8s`）與修飾鍵狀態（`Cmd`/`Shift`/`Opt`/`Ctrl`），用戶正在操作時回傳 `Exit 12` 主動退讓（可由 `--force-focus` 覆寫）。
   - **最上層視窗 Hit-Test**：送出滑鼠 `CGEvent` 前以 `CGWindowListCopyWindowInfo` 檢查目標座標最上層視窗 PID 是否確屬目標 App，杜絕誤點遮擋視窗。
   - **完整現場還原**：使用 `defer`、攔截 `SIGINT`/`SIGTERM`/`SIGHUP`，並落地 `/tmp/macaxctl.restore.json` 跨行程自癒；還原順序固定為：**① 游標位置與重新關聯 ➔ ② 原 App 與精準原視窗（`kAXRaiseAction`） ➔ ③ 比對 `changeCount` 還原全型別 `NSPasteboardItem`**。

3. **內建 Apple Vision OCR 雙軌座標定位**：
   - 直接在進程內呼叫 `VNRecognizeTextRequest`（支援 `zh-Hant`、`zh-Hans`、`en-US`、`ja-JP`），將標準化框換算成 macOS 螢幕點座標（`--boxes`、`--ocr-text`、`--fallback-ocr`），並對瀏覽器套用相對於視窗上緣的分頁列排除門檻（`max(95, winY + 70)`）。

---

### 🛠️ 編譯與安裝（Swift ＋ 純 Rust 雙版本）

| 版本 | 原始碼 | 依賴 | 產物大小（`x86_64` Release） | 背景截圖與 OCR |
| :--- | :--- | :--- | :--- | :--- |
| **Swift 版（`macaxctl`）** | `Sources/macaxctl/main.swift` | 僅 macOS 系統框架（`swiftc -O`） | `418 KB` | `ScreenCaptureKit`（`SCScreenshotManager`）➔ `screencapture -l` 備援 ＋ 進程內 Apple Vision |
| **Rust 版（`macaxctl-rs`）** | `rust/src/main.rs` | 零外部 Crate（`std` ＋ macOS 系統框架 FFI） | `523 KB`（`opt-level=3, lto=true, strip=true`） | `screencapture -l` ＋ 進程內 `VNRecognizeTextRequest` |

#### 環境需求
- macOS 14.0+（實機驗證於 **Intel x86_64 macOS 15.7.3 Sequoia**，Swift 6.2.3 & Rust `1.98.1`）
- Xcode Command Line Tools（`swiftc`），若要編譯純 Rust 版另需 `cargo` / `rustc`
- 呼叫端終端機或執行器需具備系統「輔助使用」與「螢幕錄製」權限

#### 一鍵編譯安裝（偵測到 `cargo` 時自動同時編譯安裝 Swift ＋ Rust 雙二進制）
```bash
git clone https://github.com/obhasashare2024-namo/macaxctl.git
cd macaxctl
./scripts/build.sh
# 安裝至 ~/.local/bin/macaxctl（與 ~/.local/bin/macaxctl-rs）
./scripts/install.sh
```

或個別建置：
```bash
# Swift Package Manager
swift build -c release

# 純 Rust 零依賴版
cargo build --release --manifest-path rust/Cargo.toml
```

---

### 📖 指令與範例

```bash
# 1. 背景不搶焦點截取 Chromium 單窗並跑本地 Vision OCR
macaxctl capture --app "Chromium Farm 001" --ocr --json

# 2. 智慧點擊（預設先背景 AXPress 並比對前後狀態，無反應才瞬間奪焦點擊並立刻歸還）
macaxctl click --app "Chromium Farm 001" --title "重试" --fallback-ocr --json

# 3. 嚴格禁止奪焦（若需要瀏覽器前景 HID 點擊會直接以 Exit 4 拒絕）
macaxctl click --app "Chromium Farm 001" --ocr-text "Playground" --focus never --json

# 4. 系統選單列導航（背景觸發）
macaxctl menu --app "TextEdit" --path "檔案>新增" --json

# 5. 中文 / Emoji 剪貼簿安全貼上（自動備份全型別剪貼簿並還原用戶原視窗）
macaxctl paste --app "TextEdit" --text "你好 macaxctl 雙軌測試" --restore-clipboard --json

# 6. 非阻塞輪詢等待並自動放行指定授權卡按鈕
macaxctl wait --app "Muse" --disappear "停止" --auto-press "一律允許,允許" --timeout 45 --json
```

---

### 🚦 退出碼規範

| 退出碼 | 識別名稱 | 說明 |
| :--- | :--- | :--- |
| `0` | `OK` | 執行成功（JSON 內含 `method` 與 `focusRestored`） |
| `1` | `ERROR` | 參數錯誤或找不到運行中目標 App |
| `2` | `NOT_FOUND` | 視窗、AX 元素、選單路徑或 OCR 文字未找到 |
| `3` | `PERMISSION_OR_CAPTURE` | 缺少螢幕錄製權限、`wait` 逾時或截圖失敗 |
| `4` | `ACTION_FAILED` | 未取得前景焦點、`--focus never` 拒絕奪焦、或座標被他窗遮蔽 |
| `11` | `LOCK_TIMEOUT` | 等待 `/tmp/macaxctl.focus.lock` 互斥鎖逾時 |
| `12` | `USER_ACTIVE` | 偵測到使用者正在鍵入/移動滑鼠或按住修飾鍵，主動避讓 |
| `13` | `UNCERTAIN` | 開啟 `--no-auto-fallback` 時送出動作但未觀測到 UI 變化 |

---

### 📊 Intel `x86_64` macOS 15.7.3 實機驗證記錄

**Swift 版 `macaxctl`** 與 **純 Rust 版 `macaxctl-rs`** 均已完成真實桌面與瀏覽器實測驗收：
- **Chromium（`Chromium Farm 001`）**：Swift 版在被遮擋狀態下實測以 `"method": "sck"` 背景抓圖與識字成功，前景 `Orca`（`PID 26854`）全程未切焦；Rust 版實測 `capture --ocr --boxes` 取得進程內 Vision 座標框，兩者 `tree` 均精確掃出同數 `8` 個網頁按鈕/連結元素，且 `--focus never` 對瀏覽器 OCR 點擊皆正確攔截回 `Exit 4`。
- **原生 AppKit（`TextEdit`）**：Swift 與 Rust 雙版皆實測通過零奪焦 `menu "檔案>新增"`／`"檔案>關閉"`（`axmenu_nofocus`）、`click "刪除"`（`axpress` + `verified: "true"`, `focusRestored: false`）與 `key --key q --cmd`（`postToPid`）；`paste`（`paste_restore`, `focusRestored: true`，完整保住原本多型別剪貼簿內容）與顯式 `--mode cgevent`（`cgevent_restore`, `focusRestored: true`）操作後均立即歸還原前景 App 焦點。
- **混合框架（`Muse`）**：Swift 版驗證 `tree --scope all` 跨視窗掃描、側欄按鈕背景 `AXPress` 與 `wait --appear` 狀態等候通過。

---

### 🔐 發行資產校驗碼 (`SHA256SUMS.txt`)

```text
5b04717554a09e1d4f3dc32b51315457160a7bc70f9983f52c7f35a2c1549b0b  macaxctl-v1.0.0-macos-x86_64
da9a369541c11095a5a283dca46ebada01aaa60ebedd671be53d4c84e7b03efc  macaxctl-v1.0.0-macos-x86_64.tar.gz
293a1da3d7ab8754d2bf04f992418527c13e6e346dd1878bce89732279f6d245  macaxctl-rs-v1.0.0-macos-x86_64
9c8147090195244361463f0067a427db41d014164b061afa08e5f2c238391a74  macaxctl-rs-v1.0.0-macos-x86_64.tar.gz
```

完整校驗清單位於 [packages/SHA256SUMS.txt](packages/SHA256SUMS.txt)。

---

### 📜 授權條款

採用 MIT License 開源，詳見 [LICENSE](LICENSE)。
