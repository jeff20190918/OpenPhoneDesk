# 第三方元件與授權

本專案以 GNU GPL-3.0-or-later 發布，完整條文見根目錄 `LICENSE`。本專案源自 [tmkaio/iphone-manager](https://github.com/tmkaio/iphone-manager)，原作者與各元件作者的著作權聲明依原檔保留。

## 音樂元件

Rustunes 與 OpenPhoneDesk 音樂程式碼的授權及 Rust 相依套件清單見 `native-music/`。Cargo 清單可能涵蓋非 Windows、選用及開發用相依套件，不代表每個套件都連結進目前的執行檔。Windows 二進位發布前仍須依實際建置產物核對。

## Python、Qt、PyAV 與 FFmpeg

Python 相依版本由 `requirements.txt`、`installer/desktop-requirements.txt` 與 `installer/constraints.txt` 管理。套件版本或封裝方式變更後，必須從實際建置環境重新產生授權清單與完整授權文字，不可把此文件當成特定版本的套件清冊。

Windows 桌面版另使用 PySide6／Qt for Python、PyAV 及 Gyan FFmpeg。各自授權與原始碼義務依實際封裝版本、模組、建置選項和連結方式而定。FFmpeg 上游法律說明指出，標準授權為 LGPL 2.1-or-later，若採用 GPL 元件則 GPL 條件會套用。請參考 [FFmpeg 授權說明](https://ffmpeg.org/legal.html) 與 [Qt for Python LGPL 說明](https://doc.qt.io/qtforpython-6/overviews/qtdoc-lgpl.html)。

目前本機 Windows 免安裝版的 Qt 與 FFmpeg 對應原始碼、實際模組清單和散布材料尚未完成逐項審核，因此此通知不構成該二進位可公開散布的結論。正式發布前，請依 `docs/OPEN-SOURCE-RELEASE.md` 完成核對並把對應授權文件隨包提供。

Apple 軟體、韌體及裝置資料不隨本專案散布。使用者需自行依 Apple 條款取得 Apple 元件。
