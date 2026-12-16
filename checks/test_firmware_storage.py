"""Offline checks for firmware storage. No device or network is used."""

import asyncio
import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from app import firmware, system


class FirmwareStorageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name).resolve()
        self.app = self.root / "app"
        self.dest = self.root / "downloads"
        self.legacy = self.root / "legacy" / "ipsw"
        for path in (self.app, self.dest, self.legacy):
            path.mkdir(parents=True)
        self.app_dir = patch.object(system, "application_dir", return_value=self.app)
        self.old_dir = patch.object(firmware, "IPSW_DIR", self.legacy)
        self.app_dir.start()
        self.old_dir.start()

    def tearDown(self):
        self.old_dir.stop()
        self.app_dir.stop()
        self.tmp.cleanup()

    def test_download_uses_selected_path_and_remembers_it(self):
        data = b"firmware test bytes"
        target = self.dest / "phone.ipsw"
        job = {"url": "https://updates.cdn-apple.com/phone.ipsw", "path": str(target),
               "status": "running", "bytes_done": 0, "bytes_total": len(data), "cancel": False}

        class Response:
            status_code = 200
            headers = {"Content-Length": str(len(data))}

            def __enter__(self):
                return self

            def __exit__(self, *args):
                pass

            def raise_for_status(self):
                pass

            def iter_content(self, size):
                yield data

        with patch.object(firmware.requests, "get", return_value=Response()):
            firmware.FirmwareManager()._download(job, hashlib.sha1(data).hexdigest())
        self.assertEqual(job["status"], "done")
        self.assertEqual(target.read_bytes(), data)
        self.assertEqual(firmware._saved_downloads()[job["url"]], str(target))
        self.assertFalse(target.with_suffix(".ipsw.part").exists())

    def test_cleanup_only_removes_owned_temporary_files(self):
        temp = firmware.prepare_firmware_temp()
        (temp / "old.log").write_bytes(b"123")
        (self.legacy / "old.ipsw.part").write_bytes(b"4567")
        (self.legacy / "keep.ipsw").write_bytes(b"keep")
        (self.dest / "keep.ipsw.part").write_bytes(b"keep")
        firmware._remember_download("https://updates.cdn-apple.com/selected.ipsw", self.dest / "selected.ipsw")
        (self.dest / "selected.ipsw.part").write_bytes(b"12")
        manager = firmware.FirmwareManager()
        self.assertEqual(manager.cleanup_temp(), {"files": 3, "bytes": 9})
        self.assertFalse(temp.exists())
        self.assertTrue((self.legacy / "keep.ipsw").exists())
        self.assertTrue((self.dest / "keep.ipsw.part").exists())

    def test_cleanup_refuses_active_operations_and_invalid_paths(self):
        manager = firmware.FirmwareManager()
        manager.downloads["x"] = {"status": "running"}
        with self.assertRaises(RuntimeError):
            manager.cleanup_temp()
        with self.assertRaises(ValueError):
            firmware.ipsw_target("relative.ipsw")

    def test_update_uses_app_temp_and_removes_work_directory(self):
        seen = {}

        class Output:
            async def read(self, size):
                return b""

        class Process:
            stdout = Output()
            returncode = 0

            async def wait(self):
                return 0

        async def launch(*args, **kwargs):
            seen.update(kwargs["env"])
            self.assertTrue(Path(seen["TEMP"]).is_dir())
            return Process()

        manager = firmware.FirmwareManager()
        job = {"status": "running", "log": []}
        with patch.object(asyncio, "create_subprocess_exec", side_effect=launch):
            asyncio.run(manager._run_update(job, str(self.dest / "phone.ipsw"), None))
        self.assertEqual(job["status"], "done")
        self.assertEqual(Path(seen["TEMP"]).parent, system.firmware_temp_dir())
        self.assertFalse(Path(seen["TEMP"]).exists())
        self.assertTrue(Path(job["log_file"]).is_file())


if __name__ == "__main__":
    unittest.main()
