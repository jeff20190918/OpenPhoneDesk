# OpenPhoneDesk 原生音樂後端

本目錄包含 OpenPhoneDesk 的 Windows Rust 音樂管理引擎。`opendesk-music.exe` 提供裝置資訊、唯讀音樂曲庫與本機音檔預覽；歌曲新增、刪除、標籤和播放清單流程由 Windows 桌面介面呼叫 Rustunes 移植版，操作設有預覽、明確確認及讀回核對。

## 開源元件

`rustunes/` 是本專案維護的 Rustunes 原始碼移植；上游 [rustunes](https://github.com/fbiba/rustunes) 與 `music-protocol` 採 MIT 授權。Windows GNU 相容調整、WPF 介面與管理流程由 OpenPhoneDesk 撰寫；不是複製其他管理程式的介面或二進位檔。`vendor/music-protocol` 是供獨立 Windows 掃描／解析入口使用的協定 crate 副本，MIT 授權，全文見該目錄 `LICENSE`。

USB/Lockdown 傳輸使用 Rust `idevice` 0.1.68 crate，MIT 授權，來源：[jkcoxson/idevice](https://github.com/jkcoxson/idevice)。其他 Rust 依賴及版本由 `Cargo.lock` 固定；它們仍各自依其上游授權散布。

## 建置與執行

```powershell
cargo build --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\opendesk-music.exe
```

輸出欄位為 `ok`、`devices`、`error`。掃描依賴 Apple Mobile Device Services 提供本機 usbmuxd 相容服務。沒有裝置時會回傳空清單；服務不可用或逾時則以非零狀態結束。

## Windows 與 iOS 驗證狀態

- [上游 Rustunes README](https://github.com/fbiba/rustunes) 目前列 Linux x86_64 為已測電腦，真機測試為 iPhone 16 Pro Max 的 iOS 27.0.1、27.2、27.2.1，以及一台 iOS 26.7.3；上游明載沒有播放清單編輯功能。這些上游測試不等於 OpenPhoneDesk 的 Windows 真機驗證。
- OpenPhoneDesk Windows GNU Release 已成功建置；保存的目標 iOS 27.3 Beta `user_version=2420000` 曲庫可由本機讀取及離線預覽。但此版號尚未通過裝置寫入資格，故歌曲與播放清單寫入仍停用；不能將編譯或離線解析說成已能在該 iOS 版本同步。
- 上游 [libimobiledevice](https://github.com/libimobiledevice/libimobiledevice) 是跨平台裝置服務協定函式庫；[pymobiledevice3](https://github.com/doronz88/pymobiledevice3) 是 GPL-3.0-or-later 的裝置服務／AFC 工具，在 Windows 依賴 Apple Mobile Device Service。它們不等同於 iPhone 原生 Music 曲庫同步協定。本專案將裝置通訊與音樂同步分層，授權詳見根目錄 `README.md` 及 `THIRD-PARTY-NOTICES.md`。

## 能力界線

- 無越獄時只能透過 Apple 公開/配對服務允許的範圍存取；不能任意瀏覽 iOS 私有檔案系統。
- 目標 iOS 27.3 Beta 尚無 Windows 真機寫入與原生 Music App 播放讀回結果；此版本新增、刪除、標籤和播放清單寫入皆由安全門封鎖。
- 音檔替換目前不提供：現有 Rustunes 替換是刪除後重加，無法保證保留 PID、播放清單關聯、播放／跳過次數與評分。播放清單改名、排序及成員編輯也尚無接收端驗證。程式不會以刪除重建或 AFC 覆寫冒充資料保留。
- 所有日後寫入仍須先符合目標 iOS 版型資格、顯示精確預覽並要求明確確認；本程式不會清除整個媒體庫或重建整個資料庫。
## 指定裝置唯讀資訊

```powershell
.\opendesk-music.exe --device-info <UDID>
```

此命令只使用 Apple Mobile Device Service 已有的配對記錄建立 Lockdown session，讀取 ProductType、ProductVersion、BuildVersion；不會建立或修復配對記錄，也不會傳送音樂或修改 iPhone。
## 本機音樂檔案預覽

```powershell
.\opendesk-music.exe --preview <音樂檔案>
```

此命令以 `music-protocol` 有界讀取本機音訊，回報 codec、標題、演出者、專輯、檔案大小、取樣率與聲道數。支援格式由解析器確認（MP3、MP4/M4A、ALAC、FLAC、WAV、AIFF 家族）；失敗回 JSON 並以非零狀態結束。它只檢查本機來源，不代表目標 iPhone 已支援該編碼，也不會讀寫裝置。
