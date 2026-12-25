# 參與 OpenPhoneDesk

感謝協助改善。本專案目前以 Windows 10/11 64 位元為主要桌面目標，音樂功能仍屬實驗性，請在提案中明確描述作業系統、iOS 版本、重現步驟與實際結果。

## 開發環境

- Python 3.13 64 位元
- Rust stable 與 Cargo
- Windows 建置音樂元件時需要 GNU 工具鏈（可用 `rustup target add x86_64-pc-windows-gnu`，並安裝相容的 MinGW-w64）。

一般開發可執行 `python run.py`。公司與家裡的 Windows 桌面發佈版都使用相同的絕對專案路徑 `D:\Jeff_App\iPhoneManager`，並執行同一入口：

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

產物固定更新至 `dist\OpenPhoneDesk`，免安裝 ZIP 與它同在 `dist`。`build` 只保留編譯快取與暫存，不作為啟動或交付路徑。建置會先產生 Rust 音樂後端，再封裝桌面程式，保留既有 `dist\OpenPhoneDesk\Temp`，並執行隱私與啟動檢查。

請只提交與變更直接相關的程式碼、文件和合成測試素材。不要提交使用者資料、手機配對紀錄、歌曲或封面、韌體、資料庫、日誌、擷取內容、私人截圖、建置輸出或本機路徑。變更裝置寫入或同步行為時，請說明安全驗證方式及尚未涵蓋的裝置／系統版本。

## Pull request

1. 先搜尋既有議題，描述要解決的問題及最小可重現步驟。
2. 一個變更聚焦一件事，避免夾帶格式化或不相關重構。
3. 執行受影響的建置或檢查，並在說明中分開列出已驗證與尚未驗證的項目。沒有真機驗證時請明確說明。
4. 保留原始碼、第三方授權和上游著作權聲明。

提出貢獻即表示同意以本專案的 GPL-3.0-or-later 授權提供你的貢獻；請勿提交你無權再授權的內容。
