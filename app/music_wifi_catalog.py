"""Read a stable Music database snapshot over the paired Wi-Fi AFC service."""

import hashlib
import tempfile
from pathlib import Path

from pymobiledevice3.services.afc import AfcService

from .system import application_dir

REMOTE = "/iTunes_Control/iTunes"


async def _copy_file(afc, name: str, limit: int, destination: Path | None = None) -> bytes:
    path = f"{REMOTE}/{name}"
    before = await afc.stat(path)
    size = int(before["st_size"])
    if not 0 < size <= limit:
        raise ValueError("iPhone 音樂資料檔大小超出安全範圍")
    handle = await afc.fopen(path, "r")
    digest = hashlib.sha256()
    stream = destination.open("xb") if destination else None
    try:
        remaining = size
        while remaining:
            chunk = await afc.fread(handle, min(remaining, 64 * 1024))
            if not chunk or len(chunk) > remaining:
                raise ValueError("iPhone 音樂資料檔在讀取期間變動")
            digest.update(chunk)
            if stream:
                stream.write(chunk)
            remaining -= len(chunk)
    finally:
        if stream:
            stream.close()
        await afc.fclose(handle)
    after = await afc.stat(path)
    if before.get("st_size") != after.get("st_size") or before.get("st_mtime") != after.get("st_mtime"):
        raise ValueError("iPhone 音樂資料檔在讀取期間變動")
    return digest.digest()


async def capture_wifi_catalog(lockdown, directory: Path) -> None:
    async with AfcService(lockdown) as afc:
        names = set(await afc.listdir(REMOTE))
        database = "MediaLibrary.sqlitedb"
        wal = database + "-wal"
        if database not in names:
            raise ValueError("找不到 iPhone 音樂資料庫")
        files = [(database, 64 * 1024 * 1024)]
        if wal in names:
            files.append((wal, 256 * 1024 * 1024))
        hashes = {}
        for name, limit in files:
            hashes[name] = await _copy_file(afc, name, limit, directory / name)
        for name, limit in files:
            if hashes[name] != await _copy_file(afc, name, limit):
                raise ValueError("iPhone 音樂資料庫在擷取期間變動，請稍候再讀取")
        if (wal in set(await afc.listdir(REMOTE))) != (wal in names):
            raise ValueError("iPhone 音樂資料庫日誌在擷取期間變動")


def catalog_temp_directory():
    root = application_dir() / "Temp" / "music-catalog"
    root.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(prefix="snapshot-", dir=root)
