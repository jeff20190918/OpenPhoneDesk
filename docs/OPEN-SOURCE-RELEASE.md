# OpenPhoneDesk 開源準備與發布步驟

## 目前狀態

- `LICENSE` 採 GPL-3.0-or-later。原始碼快照可供人工審閱，尚未公開或推送。
- 請建立全新的 GitHub 儲存庫，再上傳 `OpenPhoneDesk-source-public.zip` 解壓後的內容。不要把目前這份本機 Git 歷史推上去：它曾包含交接紀錄與私人截圖。
- `native-music/rustunes/docs/` 是內部研究紀錄，內容涉及真機擷取與 Apple 程式分析，本次公開快照刻意排除。原始資料仍保留在本機。
- 免安裝二進位暫不列為可公開發布。請先完成下方 FFmpeg 與 Qt 的對應原始碼、授權文件及實際套件核對。

## 你建立儲存庫時照這樣做

1. 在 GitHub 建立新的空白儲存庫，建議名稱 `OpenPhoneDesk`，授權選 GPL-3.0。建立時不要勾選自動新增 README、LICENSE 或 `.gitignore`。
2. 解壓 `build/OpenPhoneDesk-source-public.zip`，在解壓目錄開啟 PowerShell，執行：

   ```powershell
   git init -b main
   git add .
   git commit -m "Prepare OpenPhoneDesk source release"
   git remote add origin https://github.com/YOUR-GITHUB-USER/OpenPhoneDesk.git
   git push -u origin main
   ```

3. 建立儲存庫後，先從另一個乾淨資料夾重新下載原始碼，再依 `CONTRIBUTING.md` 建置一次。
4. 確認儲存庫頁面的授權、繁體中文說明、回報管道和名稱都正確後，再考慮建立第一個標籤與發佈頁。
5. 發布免安裝包前，先完成下方「二進位發布前必做」。

## 原始碼快照檢查

產生新檔名的快照（若檔案已存在，腳本會拒絕覆寫）：

```powershell
python scripts/export-public-source.py build/OpenPhoneDesk-source-public-final.zip
```

腳本只納入來源白名單、排除 Git 歷史、使用者交接資料、畫面截圖、研究文件、編譯輸出及未核准二進位，並掃描常見的本機路徑、裝置識別碼和金鑰格式。這是輔助檢查，不能取代人工逐檔審閱。不要把配對紀錄、手機資料庫、音樂、韌體、日誌、私人截圖或完整裝置診斷資料加入儲存庫。

## 二進位發布前必做

- **FFmpeg**：目前 Windows 免安裝包內含 Gyan FFmpeg 9.0.2 Essentials 靜態建置。官方授權說明指出 FFmpeg 預設為 LGPL 2.1-or-later，啟用 GPL 元件後則適用 GPL；本專案使用的這份建置須依其實際設定與隨附授權確認。備妥與該二進位完全對應的完整原始碼、建置設定、修改內容及授權文件，再把來源下載位置與二進位一起發布。只提供一般 FFmpeg 上游連結不夠。
- **Qt for Python / PySide6**：發布前確認實際使用的 Qt 模組、DLL、外掛及授權選項，附上對應授權文字與可取得的原始碼資訊，並確認套件方式符合所選授權。
- **Python 套件與 PyAV**：用本次乾淨建置產生完整第三方套件清單及授權文字，檢查實際封裝內容，不可沿用手工抄錄或舊版本清單。
- **Rust**：Cargo 清單包含可選、平台限定及開發相依套件；逐一確認實際散布執行檔所用授權及必要通知。
- **Apple 軟體**：不把 Apple 驅動程式、韌體、Apple 執行檔或由其擷取的資料放進發布包。使用者自行依 Apple 條款取得必要元件。
- **隱私**：重新檢查來源壓縮檔與二進位中的路徑、帳號、裝置識別碼、配對檔、音樂、資料庫、日誌及截圖。自動掃描通過不代表內容已人工核准。

完成所有核對後，更新本文件的狀態與來源連結，再建立正式免安裝包。此文件是發布作業清單，不是法律意見。
