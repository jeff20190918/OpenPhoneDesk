# Windows 移植說明

本目錄保留 Rustunes 上游 MIT 原始碼與授權。上游 README 記錄的是 Linux 支援；此工作樹的 Windows GNU 移植由 OpenPhoneDesk 專案維護，不能把上游 Linux 真機測試視為 Windows 或本機 iOS 版本已通過。

## 建置條件

- Rust GNU host toolchain：`stable-x86_64-pc-windows-gnu`
- LLVM-MinGW x86_64/UCRT 發行版，並設定環境變數 `LLVM_MINGW_HOME` 指向其根目錄
- 網路安裝依賴，或 Cargo registry 已有此 workspace 的套件快取

在 PowerShell 執行：

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
$env:LLVM_MINGW_HOME = 'C:\path\to\llvm-mingw'
& '..\scripts\build-rustunes-windows.ps1'
```

建置腳本只在 `%TEMP%` 放 LLVM-MinGW 自帶的 `libunwind` 與 compiler-rt 相容名稱，然後從這份原始碼產生 `target\x86_64-pc-windows-gnu\release\rustunes.exe`。不會修改或覆寫系統工具鏈檔案。

## 支援與驗證界線

Windows GNU Release 已在 OpenPhoneDesk 開發環境完成編譯；`--version`、`--help` 與目前建置的唯讀 CLI 檢查可啟動。桌面音樂 UI 已提供 iPhone 曲庫唯讀讀取、單曲 add-only 新增、單首歌曲刪除、一般播放清單新增及符合限定條件的普通同步播放清單刪除。每個寫入操作都先產生唯讀預覽，顯示精確歌曲/清單與影響範圍，使用者確認後才執行，並要求資料庫差異讀回驗證。新增歌曲使用 `push`，不使用可能移除來源檔已不存在歌曲的 `sync`。

播放清單尚不支援重新命名、排序或修改既有清單的歌曲成員。寫入操作只在資料庫版本已測且完整模型形狀通過時開放；本使用者目標 iPhone 的 `user_version=2420000` 尚未取得資格，因此該裝置的歌曲與播放清單寫入仍會被安全門阻擋。

本工作樹的 Windows GNU Release 建置通過；Windows 可執行的音訊索引便攜測試 2 項、曲庫新增/刪除模型測試 4 項通過。完整 Rust library 單元測試仍因既有測試使用 Unix-only 權限、symlink 與 FIFO API，不能在 Windows 目標編譯。最近的 Windows PnP/USB 檢查未發現已連接的 iPhone，因此目前沒有新一輪真機唯讀預覽；Windows 編譯、合成資料測試及 Linux 上游測試都不能代替目標真機/iOS 版本的曲庫讀回、歌曲播放與操作驗證。
