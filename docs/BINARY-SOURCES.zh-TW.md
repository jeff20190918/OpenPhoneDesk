# OpenPhoneDesk 開源元件原始碼索引

本文件列出 Windows 免安裝版所含第三方元件的上游原始碼位置。發布 ZIP 內含 `THIRD-PARTY-NOTICES-PYTHON.txt` 與 `FFMPEG-BUILD-CONFIG.txt`；建置設定由包內 FFmpeg 執行檔回報。重新散布或修改套件前，請依 ZIP 內實際版本及授權逐項核對。

| 套件元件 | 版本／建置 | 授權資訊 | 原始碼位置 |
|---|---|---|---|
| Gyan FFmpeg 執行檔 | 9.0.2 Essentials，靜態連結，啟用 GPL | ZIP 內附 FFmpeg `LICENSE` 與 `ffmpeg -buildconf` 建置設定。 | [Gyan 9.0.2 發布頁](https://github.com/GyanD/codexffmpeg/releases/tag/9.0.2)；[FFmpeg 9.0.2 原始碼](https://github.com/FFmpeg/FFmpeg/tree/n9.0.2)；[Gyan 外部函式庫與建置資訊](https://www.gyan.dev/ffmpeg/builds/#libraries)。建置設定列出啟用的外部函式庫；重新散布時也要取得各函式庫對應的上游原始碼。 |
| PyAV 與其 FFmpeg 函式庫 | PyAV 19.0.2；封裝函式庫回報 FFmpeg 9.0.2 | PyAV 採 BSD-3-Clause；封裝的 FFmpeg 元件各自遵循上游授權，詳見套件授權文件。 | [PyAV 原始碼](https://github.com/PyAV-Org/PyAV/tree/v19.0.2)；[PyAV FFmpeg 建置及相依套件](https://github.com/PyAV-Org/pyav-ffmpeg)。 |
| PySide6／Qt for Python | 6.12.0 | 授權選項及套件授權文本見 ZIP 內 `THIRD-PARTY-NOTICES-PYTHON.txt`。 | [PySide6 原始碼套件](https://download.qt.io/official_releases/QtForPython/pyside6/PySide6-6.12.0-src/)；[Qt for Python 授權](https://doc.qt.io/qtforpython-6/overviews/qtdoc-lgpl.html)。 |
| Qt WebEngine／Chromium | Qt WebEngine 6.12.0.140 | Qt WebEngine 含多種授權的 Chromium 第三方元件。 | [Qt WebEngine 授權與第三方元件清單](https://doc.qt.io/qtforpython-6/overviews/qtwebengine-licensing.html)；[Qt WebEngine 原始碼](https://code.qt.io/cgit/qt/qtwebengine.git/)。 |
| Python 套件 | 版本記錄於隨附授權文件 | 套件完整授權文本由相同桌面建置環境產生。 | 套件專案及來源連結列於 `THIRD-PARTY-NOTICES-PYTHON.txt`。 |
| 原生音樂引擎 | 版本與授權見套件文件 | ZIP 內 `native-music/` 含 Rustunes 與相依元件授權文件。 | 本儲存庫 `native-music/` 目錄。 |

OpenPhoneDesk 本身採 GPL-3.0-or-later。發布包不含 Apple 軟體、韌體、裝置資料庫、配對紀錄、音樂或使用者備份。本索引提供來源查找資訊，不取代依實際二進位版本逐項確認授權與對應原始碼。
