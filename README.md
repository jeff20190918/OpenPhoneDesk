# OpenPhoneDesk

[繁體中文](#繁體中文) · [English](#english)

## 繁體中文

OpenPhoneDesk 是以 [iPhone Manager](https://github.com/tmkaio/iphone-manager) 為基礎開發的開源 iPhone 管理工具，提供 Windows 免安裝桌面版。

介面支援繁體中文、簡體中文、英文、日文、韓文、俄文、西班牙文、法文、德文、義大利文及巴西葡萄牙文。

### 下載

前往 [GitHub Releases 版本下載頁](https://github.com/jeff20190918/OpenPhoneDesk/releases)下載最新的 **Windows 免安裝 ZIP**。解壓後保留完整的 `OpenPhoneDesk` 資料夾，執行 `OpenPhoneDesk.exe`；這不是安裝程式。複製到其他電腦時，也要一併複製整個資料夾。

- [繁體中文免安裝版使用說明](docs/USER-GUIDE.zh-TW.md)
- [English portable user guide](docs/USER-GUIDE.en.md)

APP 可檢查最新版本並開啟 Releases 下載頁，不會自動下載或替換程式。

### 功能

- 顯示 iPhone 裝置資訊、電池即時狀態、儲存空間及 USB／Wi-Fi 連線。
- 管理音樂、照片與影片、App、檔案及備份。
- 提供螢幕檢視與控制，以及 Apple 簽署中的 iOS 更新檢查。
- 以 Windows 桌面視窗執行；使用者資料保存在本機 Windows 資料夾。

音樂寫入功能會依裝置與 iOS 曲庫格式進行安全檢查。操作前會顯示計畫並要求確認；未支援或未驗證的變更會被阻擋。

### 系統需求

- 64 位元 Windows 10 或 Windows 11。
- iPhone，以及透過 Apple 官方管道安裝的裝置支援元件；免安裝 ZIP 不包含 Apple 元件。
- 使用 Wi-Fi 前，先以 USB 配對並信任這部電腦；之後讓 iPhone 與電腦連接至可互通的網路。

### 從原始碼建置

需要 Python 3.13 與 Git。環境設定與建置方式請見[貢獻指南](CONTRIBUTING.md)。Windows 桌面版建置指令：

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

### 隱私與授權

程式在本機執行，不會將裝置資料、音樂、配對紀錄或備份上傳至本專案。只有使用相關功能時才會連線至對應的線上服務。第三方元件授權請見[第三方授權清單](THIRD-PARTY-NOTICES.md)。

本專案採用 [GPL-3.0-or-later](LICENSE)，與 Apple Inc. 無隸屬或背書關係。

[返回語言選單](#openphonedesk)

## English

OpenPhoneDesk is an open-source iPhone manager for Windows, derived from [iPhone Manager](https://github.com/tmkaio/iphone-manager). It is available as a portable desktop app.

The interface supports Traditional Chinese, Simplified Chinese, English, Japanese, Korean, Russian, Spanish, French, German, Italian, and Brazilian Portuguese.

### Download

Download the latest **Windows portable ZIP** from [GitHub Releases](https://github.com/jeff20190918/OpenPhoneDesk/releases). Extract the complete `OpenPhoneDesk` folder and run `OpenPhoneDesk.exe`; this is not an installer. Keep the folder contents together when moving it to another computer.

- [English portable user guide](docs/USER-GUIDE.en.md)
- [繁體中文免安裝版使用說明](docs/USER-GUIDE.zh-TW.md)

The app can check the latest release and open the Releases page. It does not download or replace the app automatically.

### Features

- View iPhone device details, live battery status, storage, and USB/Wi-Fi connection.
- Manage music, photos and videos, apps, files, and backups.
- Use screen viewing and control, and check for signed iOS updates.
- Run from a local Windows desktop window; user data remains in local Windows folders.

Music write support depends on the device and iOS library format. Operations show a plan and require confirmation; unsupported or unverified changes are blocked by safety checks.

### Requirements

- Windows 10 or 11, 64-bit.
- An iPhone and Apple device-support components installed through Apple's official channels. They are not included in the portable ZIP.
- For Wi-Fi, first pair and trust the computer over USB, then keep both devices on a network where they can reach each other.

### Build from source

Requires Python 3.13 and Git. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and build instructions. The Windows desktop package is built with:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

### Privacy and licenses

The app runs locally and does not upload device data, music, pairing records, or backups to this project. Online services are contacted only when their related feature is used. See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for component notices.

Licensed under [GPL-3.0-or-later](LICENSE). OpenPhoneDesk is not affiliated with Apple Inc. or endorsed by it.

[Back to language selection](#openphonedesk)

### Backup viewing and editing

The backup viewer supports messages, contacts, call history, notes, calendars and Safari bookmarks. Supported unencrypted backups can be edited as separate partial backups for contact fields and legacy plain-text notes. The original is preserved; restore the new copy manually. Modern notes and encrypted backups cannot currently be edited.
