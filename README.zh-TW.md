# OpenPhoneDesk（繁體中文版）

OpenPhoneDesk 源自 [iPhone Manager](https://github.com/tmkaio/iphone-manager)，保留上游 GPL 授權及版權聲明。本版本加入 Windows 桌面版、音樂管理、繁體中文與重新設計的介面。

以 GPL-3.0-or-later 開源的 Windows 桌面 iPhone 管理工具。本地視窗由 Edge App 模式承載，伺服器只監聽本機 `127.0.0.1`。

## 音樂管理

- 讀取原生「音樂」App 的歌曲與播放清單。
- 加入一首或多首本機音樂；刪除所選歌曲；修改 Rustunes 已驗證所有權歌曲的標籤。尚未納入 Rustunes 管理的歌曲可能被後端拒絕，UI 不會略過安全檢查。
- 匯入 FLAC 時可選擇以 FFmpeg 無損轉成 ALAC；傳送期間顯示逐首進度，並在完成時列出已驗證曲目。
- 可將所選歌曲從 iPhone 匯出至暫存資料夾，並在音樂頁播放預覽。
- 匯入遇到已存在或來源重複的歌曲時，Rustunes 依其安全規則略過或要求解決；如需替換既有曲目，可在曲庫選歌後使用「替換音檔」預覽流程。
- 建立、刪除一般同步播放清單，並預覽名稱、成員與順序調整。
- 將 iPhone 本機歌曲音訊匯出至電腦，並建立曲庫清單與校驗紀錄。
- 音檔替換使用同一歌曲 ID 的備份交易；預覽會列出播放次數、評分及受影響播放清單，套用時保留這些關聯並留存舊音檔及曲庫備份。
- 播放清單成員編輯會先在本機副本驗證資料表差異；僅符合目前實驗版型才會開放套用，並備份原曲庫。
- 所有裝置寫入都由原生音樂引擎列出本次影響，再由使用者確認。刪歌沿用同一個引擎工作階段讀取影響並等待確認，不會為確認而先另開一次預覽程序。

音樂引擎採用 `native-music/` 的 Rustunes 與 OpenPhoneDesk Windows 移植原始碼。Rustunes 上游目前以 Linux 為已測平台；這份 Windows GNU 移植及真機寫入仍須按 Windows、裝置型號和 iOS 版本驗證。iOS 27.3 Beta（MediaLibrary 2420000）實驗寫入預設關閉，只有使用者勾選後才會將實驗旗標交給引擎；曲庫版型不符時仍會拒絕操作。這不是越獄工具，iOS 允許的資料存取範圍仍受 Apple 配對服務限制。

## 執行與建置

- 開發執行：`python run.py`
- Windows 免安裝桌面版：執行 `powershell -ExecutionPolicy Bypass -File installer\build-desktop.ps1`，完成後啟動 `build\desktop-dist\OpenPhoneDesk\OpenPhoneDesk.exe`。複製到其他電腦時，請保留整個 `OpenPhoneDesk` 資料夾；不需另裝 Python 或 Edge。
- 免安裝包以 PySide6 桌面視窗承載現有管理介面，程式只在本機 `127.0.0.1` 提供服務；設定與備份存於 `%LOCALAPPDATA%\iPhoneManager`。
- 音樂 Rust 原始碼、Cargo.lock、必要授權與第三方套件清單都保留在 `native-music/`，桌面包內含本機音樂引擎執行檔。

其他相片、影片、App、可存取檔案、備份還原、螢幕控制及 iOS 更新功能，請參考英文版 [README.md](README.md)。

## 開源發佈檢查

公開原始碼與二進位前，請參閱 [開源發佈檢查](docs/OPEN-SOURCE-RELEASE.md)。內附 FFmpeg 與 Qt 元件的授權及對應原始碼需分別核對。

貢獻方式：[CONTRIBUTING.md](CONTRIBUTING.md) · 安全問題：[SECURITY.md](SECURITY.md) · 第三方授權：[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)
