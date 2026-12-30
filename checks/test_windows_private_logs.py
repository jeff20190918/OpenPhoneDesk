import os
import tempfile
import unittest
from pathlib import Path

from app.windows_private import _split_legacy_failed_logs


class LogPermissionsTests(unittest.TestCase):
    def test_only_known_two_link_logs_are_split(self):
        class Permissions:
            def secure(self, path, directory):
                self.assert_private_copy = not directory and path.stat().st_nlink == 1

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).absolute()
            logs = root / "logs"
            failed = logs / "failed"
            failed.mkdir(parents=True)
            for name in ("123-4.log", "456-7.log"):
                (logs / name).write_bytes(b"failure log")
                os.link(logs / name, failed / name)
            os.link(logs / "456-7.log", root / "external.log")
            permissions = Permissions()
            _split_legacy_failed_logs(root, permissions)
            self.assertTrue(permissions.assert_private_copy)
            self.assertEqual((logs / "123-4.log").stat().st_nlink, 1)
            self.assertEqual((failed / "123-4.log").stat().st_nlink, 1)
            self.assertEqual((failed / "123-4.log").read_bytes(), b"failure log")
            self.assertEqual((logs / "456-7.log").stat().st_nlink, 3)
