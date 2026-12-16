# 音樂驗收

## Windows 離線檢查

先依 `native-music/scripts/build-rustunes-windows.ps1` 設定 Rust GNU 與 LLVM-MinGW 工具鏈環境。在 `native-music/rustunes` 執行下列測試。

```powershell
cargo +stable-x86_64-pc-windows-gnu test --locked --target x86_64-pc-windows-gnu -p music-protocol --features offline-test-support --test artwork_inventory --test catalog_mutation --test native_session_templates --test other_audio_portable --test pcm_fingerprint
cargo +stable-x86_64-pc-windows-gnu test --locked --target x86_64-pc-windows-gnu -p rustunes --test playback_history
```

上述測試涵蓋協定資料、增刪曲目指令、封面及音訊資料檢查。Windows 的解碼 PCM 指紋功能目前明確回報不支援；測試驗證此限制。

可用 `offline-acceptance` 功能與 `OPENDESK_HISTORY_CAPTURE` 環境變數回放本機保留的 `observe-*` 目錄。該目錄需包含 `sql-before`、`sql-after`，其上兩層需有 `edit.plist`。執行 `playback_history` 測試時加上 `--features offline-acceptance -- --include-ignored`。回放只讀取本機資料，不連線或寫入手機。保留資料可能包含私人資訊，請勿提交。

完整 rustunes 單元測試仍有 Unix 專用測試及過期測試介面，在 Windows 無法編譯。此限制需在跨平台測試維護時另行處理。

## 真機驗收

在已備份的測試裝置使用自行建立的測試歌曲，分別驗證新增、刪除、標籤修改及重新讀取。USB 與 Wi-Fi 各測一次，並檢查中斷後的批次結案。刪除前確認選取的歌曲，保留測試紀錄。
