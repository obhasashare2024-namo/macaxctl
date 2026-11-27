---
name: macaxctl
description: macOS Intel x86_64 原生「零遠端 LLM」Zero-Focus 優先 + 瞬間奪焦歸還雙軌桌面 UI 自動化與本地 Vision OCR 技能（原名 mac-axocr；Accessibility AXUIElement + AXPress + ScreenCaptureKit SCScreenshotManager + CGEvent + Apple Vision）。Use whenever 需要在 macOS 上背景免奪焦或瞬間奪焦後立刻還原焦點操作桌面應用（原生 AppKit / Catalyst / Electron / Chromium）、破解 WebLLM Farm 登入牆/會話過期「重试」/促銷遮罩、讀取視窗/選單文字、送出 UTF-8 貼上與快捷鍵，或做無遠端模型的純本地圖文驗收時。關鍵觸發：macaxctl、mac-axocr、本地 OCR、macos-ocr、AXUIElement、AXEnhancedUserInterface、AXManualAccessibility、AXPress、ScreenCaptureKit、CGEvent、視窗截圖識別、免奪焦點擊。
---

# macaxctl — macOS x86 Zero-Focus 優先 + 瞬間奪焦歸還雙軌自動化技能

> **定位**：完全運行於本機 Intel x86_64（macOS 15 Sequoia），**零遠端 LLM / 零雲端 API 消耗**，且不依賴未文件化的 SkyLight 私有 SPI。
> 結合 **Accessibility (`AXUIElement` + `AXPress` + `AXMenuBar` + 前後狀態快照比對)**、**`ScreenCaptureKit` (`SCScreenshotManager`) 背景單窗截圖**（自動降級 `screencapture -l`）、**`Vision` (`VNRecognizeTextRequest`) 螢幕座標框**、以及 **帶鎖與人工操作避讓的瞬間奪焦歸還 (`FocusSessionManager`)**。
> 獨立開源倉庫：[`obhasashare2024-namo/macaxctl`](https://github.com/obhasashare2024-namo/macaxctl)（R2D 本地倉庫：`/mnt/r2d/repo/macaxctl`）。

---

## 一、雙軌執行策略矩陣（預設 Zero-Focus ➔ 不順利才瞬間奪焦歸還）

| 旗標組合 | L0 (`AXPress` / `AXMenuBar` / `AXValue`) | L1 (`CGEvent.postToPid` + `SCK` 截圖) | L2 (瞬間奪焦 + 立刻歸還原焦點/游標) | `--fallback-ocr` 行為 |
| :--- | :--- | :--- | :--- | :--- |
| **`--focus auto`（預設）** | 優先執行並以 `AXSnapshot` 輪詢驗證 | 背景鍵盤/支援場景使用（`.privateState`, `localEventsSuppressionInterval = 0`） | 僅在 L0/L1 無可觀測變化且重檢目標仍在時觸發，結束立刻還原 | 先背景 `SCK` 抓圖識字，再依情況選背景或瞬間奪焦點擊後歸還 |
| **`--focus never` 或 `--no-activate`** | 允許 | 允許（嚴格不奪焦） | **嚴格禁止**（不切換前景；瀏覽器 HID OCR 點擊亦禁止，回傳 exit `4`） | 僅限非瀏覽器原生應用背景投遞 |
| **`--focus always` 或 `--mode cgevent`** | 跳過 | 跳過 | 直接取鎖檢查閒置 ➔ 奪焦點擊 ➔ 立刻歸還（可用 `--no-restore-focus` 關閉歸還） | 截圖識字後直接 L2 點擊並歸還 |
| **加上 `--no-auto-fallback`** | 允許 | 允許 | 禁止自動升級（若 L0/L1 無可觀測變化則回 exit `13`，防非冪等按鈕連按） | 同左 |

### 防誤擊與現場還原安全護欄
1. **全域互斥鎖**：使用 `flock`（`/tmp/macaxctl.focus.lock`，5 秒逾時 exit `11`）串行化會動用前景、游標或剪貼簿的操作。
2. **人工操作避讓**：奪焦前檢查 `CGEventSource.secondsSinceLastEventType(.combinedSessionState, ...)`（< `0.8s`）或按住 `Cmd/Shift/Opt/Ctrl`，偵測到使用者操作中直接中止（exit `12`），可由 `--force-focus` 顯式覆寫。
3. **座標 Hit-Test**：送出滑鼠 `CGEvent` 前以 `CGWindowListCopyWindowInfo` 驗證座標最上層視窗 PID 屬於目標 App，避免誤點遮擋視窗。
4. **完整還原（`defer` + `SIGINT/SIGTERM/SIGHUP` + 狀態檔自癒）**：依序還原鼠標位置（`CGWarpMouseCursorPosition` + `CGAssociateMouseAndMouseCursorPosition(1)`）、原前景 App 與原本那個視窗（`kAXRaiseAction`）、以及完整多型別剪貼簿（比對 `changeCount` 防覆寫使用者新複製內容）。

---

## 二、隨附原生 CLI 工具：`scripts/macaxctl` & `scripts/macaxctl-rs`

- **Swift 版（預設）**：`/Volumes/disk1/data_namobuddha/.gemini/config/skills/macaxctl/scripts/macaxctl`（已同步連結至 `~/.local/bin/macaxctl`，由 [`macaxctl.swift`](file:///Volumes/disk1/data_namobuddha/.gemini/config/skills/macaxctl/scripts/macaxctl.swift) 以 `swiftc -O` 編譯為單檔 `Mach-O 64-bit executable x86_64`）。
- **純 Rust 零依賴版（`macaxctl-rs`）**：`/Volumes/disk1/data_namobuddha/.gemini/config/skills/macaxctl/scripts/macaxctl-rs`（已同步連結至 `~/.local/bin/macaxctl-rs`，零第三方 crate，由 `rust/src/main.rs` 透過系統框架 FFI 編譯為 523 KB `Mach-O 64-bit executable x86_64`，與 Swift 版共享相同 CLI 旗標、退出碼與 L0/L1/L2 雙軌語義）。

### 常用指令速查

```bash
MACAXCTL="/Volumes/disk1/data_namobuddha/.gemini/config/skills/macaxctl/scripts/macaxctl"

# 1. 檢查 AX 權限與目標視窗（自動支援中英文名與 Bundle ID；加 --all-spaces 含跨桌面視窗）
"$MACAXCTL" status --app "Chromium Farm 001" [--all-spaces] [--json]

# 2. 掃描元件樹（預設零奪焦；支援單視窗 / 多視窗+選單列 / 純選單列）
"$MACAXCTL" tree --app "Chromium Farm 001" --role AXButton,AXLink --query "登入"
"$MACAXCTL" tree --app "Muse" --scope all --query "電腦控制"
"$MACAXCTL" tree --app "Muse" --scope menubar --role AXMenuBarItem,AXMenuItem --max-depth 3

# 3. 點擊（預設 --focus auto 先試 AXPress 並比對前後狀態，無反應且元素仍在才 L2 瞬間奪焦歸還）
"$MACAXCTL" click --app "Chromium Farm 001" --title "重试" --fallback-ocr
"$MACAXCTL" click --app "Muse" --scope all --title "使用電腦"
"$MACAXCTL" click --app "Muse" --title "回覆" --last --focus never
"$MACAXCTL" click --app "Calculator" --ocr-text "5" --json

# 4. 系統選單列導航（預設免奪焦嘗試 AXPress；自動相容 ... / … / ⋯ 省略號）
"$MACAXCTL" menu --app "TextEdit" --path "檔案>新增" --json
"$MACAXCTL" menu --app "Muse" --path "Muse>設定..." --json

# 5. UTF-8 中文/長文貼上與快捷鍵（背景優先 L0 AXValue / postToPid；需前景貼上時自動瞬間奪焦並還原全型別剪貼簿）
"$MACAXCTL" paste --app "TextEdit" --text "你好 macaxctl" --restore-clipboard --json
"$MACAXCTL" paste --app "Muse" --title "傳送訊息" --contains --stdin --submit < msg.txt
"$MACAXCTL" key --app "Chromium Farm 001" --key r --cmd

# 6. 非阻塞狀態等待 / 彈窗看門狗（預設零奪焦）
"$MACAXCTL" wait --app "Muse" --disappear "停止" --auto-press "一律允許,允許" --timeout 45 --json
"$MACAXCTL" wait --app "TextEdit" --appear "你好 macaxctl" --timeout 10 --json

# 7. 背景單窗截圖 + 本地 Vision OCR / 座標框（優先 ScreenCaptureKit，失敗/黑圖自動降級 screencapture）
"$MACAXCTL" capture --app "Chromium Farm 001" --ocr --json --out /Volumes/disk1/tmp/visual_verify/farm001.png
"$MACAXCTL" capture --app "Muse" --bounds --boxes --activate --json --out /Volumes/disk1/tmp/visual_verify/muse.png
```

### 退出碼契約
| Exit Code | 語意 | 說明 |
| :--- | :--- | :--- |
| `0` | `OK` | 執行成功（回傳 JSON 含 `method` 與 `focusRestored`） |
| `1` | `ERROR` | 參數錯誤或找不到運行中目標 App |
| `2` | `NOT_FOUND` | 視窗 / AX 元素 / 選單路徑 / OCR 文字未找到 |
| `3` | `PERMISSION_OR_CAPTURE` | 缺少螢幕錄製權限、`wait` 逾時或截圖失敗 |
| `4` | `ACTION_FAILED` | 未取得前景焦點、`--focus never` 拒絕奪焦、或 Hit-Test 被他窗遮蔽 |
| `11` | `LOCK_TIMEOUT` | 等待 `/tmp/macaxctl.focus.lock` 逾時 |
| `12` | `USER_ACTIVE` | 偵測到使用者正在輸入或按住修飾鍵，主動避讓不搶焦 |
| `13` | `UNCERTAIN` | `--no-auto-fallback` 下送出動作但無法觀測到狀態變化（防重複點擊） |

---

## 三、與 `webllm-farm` 的介面契約與對齊規範

`webllm-farm` 透過以下入口引用本獨立技能，升級或重編時**必須保持向後相容**：
- 核心救援腳本：[`farm_reauth_macaxctl.js`](file:///Volumes/disk1/webllmfarm/skills/webllm-farm/scripts/farm_reauth_macaxctl.js)（預設優先使用純 Rust 版 `/Volumes/disk1/data_namobuddha/.gemini/config/skills/macaxctl/scripts/macaxctl-rs`，可用 `--swift` 切換 Swift 版；相容舊入口 `farm_reauth_axocr.js` 亦自動轉接至 `macaxctl-rs`）
- 守護與技能說明：[`farm_slave_guardian.js`](file:///Volumes/disk1/webllmfarm/skills/webllm-farm/scripts/farm_slave_guardian.js) 與 [`webllm-farm/SKILL.md`](file:///Volumes/disk1/webllmfarm/skills/webllm-farm/SKILL.md)
- **雙輪對齊策略（已落地於 `farm_reauth_macaxctl.js`）**：
  1. `clickAny` 第一輪強制帶 `--focus never` 嘗試無焦點背景點擊；全部候選失敗後，第二輪改帶 `--focus auto --fallback-ocr` 允許瞬間奪焦並立即歸還原焦點。
  2. `capture --ocr --json --out` 維持 `{ ok, windowId, path, ocr }` 相容欄位（外加 `method: "sck"|"screencapture"`）。
  3. 瀏覽器實例（`Chromium Farm 001..00x`）未傳 `--min-y` 時依視窗上緣自動對齊分頁列過濾（`max(95, winY + 70)`），且以嚴格 Bundle ID／名稱比對取代危險子字串，避免誤判。
  4. **建議瀏覽器啟動參數**：建議為 Farm Chromium 實例保留 `--disable-backgrounding-occluded-windows` 與 `--disable-renderer-backgrounding`，避免視窗被遮擋時 SCK 抓到暫停合成的舊幀。

---

## 四、儲存空間與權限守則

- **截圖落盤路徑**：預設寫入 `/Volumes/disk1/tmp/visual_verify/`（檔案權限 `0600`），嚴禁大量寫入系統 `/tmp`。
- **TCC 權限門禁**：CLI 僅用 `CGPreflightScreenCaptureAccess()` 只讀檢測，絕不主動彈窗卡住背景任務；若 `AXIsProcessTrusted` 為 `false` 或 `ScreenCapture` 未授權，應直接回報阻礙給用戶賦權，嚴禁修改系統 TCC 資料庫。
- **與 `visual-ocr-report-gate` 分工**：`visual-ocr-report-gate` 管「匯報前的斷言驗收紀律」；`macaxctl` 提供「Zero-Focus 優先 + 瞬間奪焦歸還 + 本地 Vision OCR」完整實作工具鏈。
