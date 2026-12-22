import plistlib
import sqlite3
import unittest
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock, PropertyMock, patch

from app.backups import BackupError, Backups
from app.files import FileBrowser


class FolderTests(unittest.IsolatedAsyncioTestCase):
    async def test_document_root_and_subfolder(self):
        afc = Mock()
        afc.exists = AsyncMock(return_value=False)
        afc.makedirs = AsyncMock()
        afc.close = AsyncMock()
        browser = FileBrowser(Mock())
        browser._docs_only[("phone", "app:test")] = True
        browser._open = AsyncMock(return_value=afc)
        await browser.mkdir("phone", "app:test", "/New")
        afc.makedirs.assert_awaited_with("/Documents/New")
        await browser.mkdir("phone", "app:test", "/Documents/New/Sub")
        afc.makedirs.assert_awaited_with("/Documents/New/Sub")
        await browser.mkdir("phone", "media", "/New")
        afc.makedirs.assert_awaited_with("/New")

    async def test_existing_and_invalid_names(self):
        afc = Mock()
        afc.exists = AsyncMock(return_value=True)
        afc.makedirs = AsyncMock()
        afc.close = AsyncMock()
        browser = FileBrowser(Mock())
        browser._open = AsyncMock(return_value=afc)
        with self.assertRaises(FileExistsError):
            await browser.mkdir("phone", "media", "/Existing")
        with self.assertRaises(ValueError):
            await browser.mkdir("phone", "media", "/../bad")
        afc.makedirs.assert_not_awaited()


class BackupTests(unittest.IsolatedAsyncioTestCase):
    async def test_unknown_encryption_is_an_error(self):
        lockdown = Mock()
        lockdown.get_value = AsyncMock(side_effect=OSError("disconnected"))
        devices = Mock()
        devices.get = AsyncMock(return_value=SimpleNamespace(lockdown=lockdown))
        with self.assertRaises(BackupError):
            await Backups(devices, lambda: None).device_info("phone")

    async def test_delete_rejects_unrelated_folder(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            other = root / "unrelated"
            other.mkdir()
            (other / "keep.txt").write_text("keep")
            with patch.object(Backups, "root", new_callable=PropertyMock, return_value=root):
                with self.assertRaises(BackupError):
                    Backups(None, lambda: None).delete(str(other))
            self.assertTrue((other / "keep.txt").exists())

    async def test_merge_rejects_missing_file(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            current, snap, out = root / "current", root / "snapshot", root / "work" / "phone"
            for folder in (current, snap):
                folder.mkdir()
                for name, data in (("Info.plist", {}), ("Status.plist", {}), ("Manifest.plist", {"IsEncrypted": False})):
                    (folder / name).write_bytes(plistlib.dumps(data))
                with closing(sqlite3.connect(folder / "Manifest.db")) as conn:
                    conn.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
                    conn.execute("INSERT INTO Files VALUES (?, ?, ?, ?, ?)",
                                 ("a" * 40, "HomeDomain", "Library/AddressBook/db", 1, None))
                    conn.commit()
            with self.assertRaises(BackupError):
                Backups(None, lambda: None)._merge(current, snap, out, {"kind": "contacts"}, "")

    async def test_restore_rejects_path_traversal(self):
        backups = Backups(None, lambda: None)
        with self.assertRaises(BackupError):
            backups.start_restore_full("phone", "../other")
        with self.assertRaises(BackupError):
            backups.start_restore_snapshot("phone", "../other")


if __name__ == "__main__":
    unittest.main()
