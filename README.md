# OpenPhoneDesk

OpenPhoneDesk is an open-source iPhone manager for Windows, derived from [iPhone Manager](https://github.com/tmkaio/iphone-manager). The current release is a portable Windows desktop app with a Traditional Chinese interface and music management.

繁體中文： [README.zh-TW.md](README.zh-TW.md) · English

## Download

Download the latest **Windows portable ZIP** from [GitHub Releases](https://github.com/jeff20190918/OpenPhoneDesk/releases). Extract the complete `OpenPhoneDesk` folder and run `OpenPhoneDesk.exe`; this is not an installer. Keep the folder contents together when moving it to another computer.

- [English portable user guide](docs/USER-GUIDE.en.md)
- [繁體中文免安裝版使用說明](docs/USER-GUIDE.zh-TW.md)

The app can check the latest release and open the Releases page. It does not download or replace the app automatically.

## Features

- View iPhone device details, live battery status, storage, and USB/Wi-Fi connection.
- Manage music, photos and videos, apps, files, and backups.
- Use screen viewing and control, and check for signed iOS updates.
- Run from a local Windows desktop window; user data remains in local Windows folders.

Music write support depends on the device and iOS library format. Operations show a plan and require confirmation; unsupported or unverified changes are blocked by safety checks.

## Requirements

- Windows 10 or 11, 64-bit.
- An iPhone and Apple device-support components installed through Apple's official channels. They are not included in the portable ZIP.
- For Wi-Fi, first pair and trust the computer over USB, then keep both devices on a network where they can reach each other.

## Build from source

Requires Python 3.13 and Git. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and build instructions. The Windows desktop package is built with:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-desktop.ps1
```

## Privacy and licenses

The app runs locally and does not upload device data, music, pairing records, or backups to this project. Online services are contacted only when their related feature is used. See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for component notices.

Licensed under [GPL-3.0-or-later](LICENSE). OpenPhoneDesk is not affiliated with Apple Inc. or endorsed by it.
