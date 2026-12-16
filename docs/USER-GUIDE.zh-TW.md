# OpenPhoneDesk 免安裝版使用說明

## 下載與啟動

1. 到 [GitHub 發佈頁](https://github.com/jeff20190918/OpenPhoneDesk/releases)下載 Windows 免安裝壓縮檔。
2. 將壓縮檔解壓到有足夠空間的資料夾；請保留整個 `OpenPhoneDesk` 資料夾及其內容，不要只複製執行檔。
3. 執行 `OpenPhoneDesk.exe`。不需要安裝 Python 或另外安裝瀏覽器。

要查看是否有新版，從側邊欄或首頁開啟「版本更新」，按「檢查 APP 更新」。程式會比對 GitHub 上的最新正式版；按「開啟版本下載頁」後自行下載 ZIP。APP 不會自動下載或替換檔案。

本包適用於 64 位元 Windows。若 Windows 顯示安全提示，請先確認檔案確實來自本專案的 GitHub 發佈頁，再依自己的安全政策處理。

## 連接 iPhone

- 初次使用建議以 USB 連接，並在 iPhone 上解鎖、允許配對及信任這部電腦。
- Wi‑Fi 連線需要先完成 USB 配對，並讓電腦與 iPhone 位於可互相連線的網路；若裝置未回應，請喚醒 iPhone，或重新以 USB 配對及信任。
- Apple 裝置支援元件不包含在本包內。若 Windows 無法辨識 iPhone，請依 Apple 官方方式安裝或修復裝置支援元件。

## 音樂與其他功能

音樂頁可讀取曲庫、加入音樂、刪除歌曲及編輯支援的標籤。寫入前會顯示操作內容並要求確認；若安全檢查拒絕操作，請依畫面提示處理，不要反覆強制執行。FLAC 轉 ALAC、封面驗證等部分音訊功能使用包內 FFmpeg。

相片、檔案、App、備份、螢幕控制及 iOS 更新的可用範圍受 iOS、Apple 配對服務、裝置狀態與網路條件限制。iOS 更新只會在 Apple 仍簽署相容版本時提供；操作前請備份裝置並保持連線。

## 資料與隱私

程式在本機執行，設定、暫存及備份存放於 Windows 使用者的本機資料夾。程式不會把這些資料上傳到本專案。iCloud、Apple 韌體或其他線上服務只有在使用對應功能時才會連線至該服務。

## 授權與回報

本程式採 GPL-3.0-or-later。第三方元件及授權資訊請見包內 `THIRD-PARTY-NOTICES.md`。本專案與 Apple Inc. 無隸屬或背書關係。

原始碼、問題回報與版本資訊：[OpenPhoneDesk GitHub](https://github.com/jeff20190918/OpenPhoneDesk)。
