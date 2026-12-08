# 台灣用語指南

本指南記錄 OpenTaskbar 的繁體中文（台灣）介面和文件用語。翻譯以自然、清楚、符合台灣軟體介面慣例為目標，不以逐字對照簡體中文為目標。

## 介面慣用語彙

| 英文概念 | 繁體中文（台灣）用語 | 使用方式 |
| :--- | :--- | :--- |
| Dock | Dock | 指 OpenTaskbar 的浮動程式列，保留產品介面中的名稱；不要譯為「停靠欄」或「程式塢」。 |
| Windows taskbar | Windows 工作列 | 指 Windows 原生工作列，與 OpenTaskbar 的 Dock 區分。 |
| Dynamic Island | 動態島 | 採用台灣官方譯名；不使用「靈動島」。 |
| application / app | 應用程式 | 介面文字以「應用程式」為主，不以「應用」單獨指稱程式。 |
| widget | 小工具 | 介面、文件和目錄一律使用「小工具」。 |
| File Shelf / File Drop | 檔案暫存區 | 指暫時保留檔案參照和文字片段的區域，不是 Windows 通知區域。 |
| AI session / focus session | 工作階段／專注時段 | 服務工作階段與專注計時分開表達。 |
| local device data | 本機資料 | 指目前電腦上的檔案、設定或資料。 |
| background app | 背景應用程式 | 指在背景執行的應用程式；不與後台（管理介面）混用。 |
| notification area / tray | 通知區域 | Windows 通知區域及其圖示；避免用「托盤」。 |
| window | 視窗 | Windows 應用程式視窗。 |
| pin / unpin | 釘選／取消釘選 | 用於 Dock、Windows 工作列、記事和清單項目。 |
| Settings | 設定 | 設定頁面、設定檔和設定操作均使用「設定」。 |
| file / folder | 檔案／資料夾 | 指本機檔案系統項目；文件一詞只用於文件內容。 |
| keyboard shortcut | 快速鍵 | 例如「鍵盤快速鍵」。 |
| layout | 版面配置 | 用於 Dock、顯示器和鍵盤配置；不以「佈局」為一般介面詞。 |
| profile | 設定檔 | 指可切換的設定組合，不使用「配置檔」。 |
| default | 預設 | 用於預設值、預設主題和預設設定。 |
| save / restore | 儲存／還原 | 用於設定和使用者資料。 |
| process / program | 處理程序／程式 | 「處理程序」指 Windows process；「程式」指可執行軟體。 |
| data | 資料 | 一般產品介面用「資料」，不因簡繁轉換而改成「數據」。 |
| click / right-click | 按一下／按一下滑鼠右鍵 | 讓操作說明具體明確。 |
| hover | 將滑鼠游標停留 | 說明以滑鼠游標停留於控制項上觸發的操作。 |
| drag | 拖曳 | 用於拖放、重新排列和移動項目。 |
| permission / access | 權限／存取 | 例如「存取權限」、「系統管理員權限」。 |
| repository | 儲存庫 | 用於 Git 和 GitHub repository。 |
| pixel | 像素 | 例如圖示或 Dock 尺寸。 |
| theme token | 主題 Token | 用於主題編輯器的可自訂設計值；不要和存取權杖混淆。 |
| access token | 存取權杖 | 用於 API 或 GitHub 憑證。 |

## 保留不翻譯的名稱

產品、品牌、Windows 專有名稱、服務提供者、指令列參數、程式碼識別字、檔案格式、協定值和 URL 依原樣保留，例如 OpenTaskbar、Windows、GitHub、Claude、OpenRouter、API、DPAPI、<code>opentaskbar://</code> 和 <code>.otbackup</code>。必要時可在第一次出現時附上繁體中文說明。

Dynamic Island 的介面文字使用「動態島」；API、GitHub 等固定產品名稱與識別字則保留原文。

## 翻譯自我檢查

- 語言標籤使用「繁體中文（台灣）」，內容使用台灣慣用的介面詞彙。
- 區分 Dock 與 Windows 工作列、背景與後台、程式與處理程序。
- 使用「動態島」、「小工具」、「通知區域」、「應用程式」、「釘選」等一致用語。
- 保留所有格式佔位符（如 <code>{0}</code>）、檔名、快速鍵、品牌、設定鍵和協定值。
- 確認新增或變更的介面字串沒有空值、沒有遺漏，並且各語言目錄的鍵值集合一致。
- 以實際 UI 情境檢查字詞是否自然；不要只根據字典命中就自動替換有歧義的詞。

## 次要詞彙參考

[taiwanizer](https://github.com/Hans-Hanlin/taiwanizer) 和 [taiwan-md](https://github.com/frank890417/taiwan-md) 僅作為次要用語檢視參考。其詞彙建議須依 OpenTaskbar 的介面情境判斷，不直接套用詞庫或自動取代可能具有多種意思的詞。
