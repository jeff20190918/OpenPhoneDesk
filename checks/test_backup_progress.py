import threading
import unittest
from unittest.mock import AsyncMock, Mock

from app.backups import BackupError, Backups


class BackupProgressTests(unittest.IsolatedAsyncioTestCase):
    async def test_call_history_requires_encryption(self):
        from app.server import BackupBody, backup_start
        from unittest.mock import patch

        with patch("app.server.devices.get", new_callable=AsyncMock), \
             patch("app.server.backups.device_info", new_callable=AsyncMock,
                   return_value={"will_encrypt": False}), \
             patch("app.server.backups.start_backup") as start:
            with self.assertRaises(BackupError):
                await backup_start("phone", BackupBody(items=["call_history"]))
            start.assert_not_called()

    async def test_encrypted_call_history_starts_with_password(self):
        from app.server import BackupBody, backup_start
        from unittest.mock import patch

        with patch("app.server.devices.get", new_callable=AsyncMock), \
             patch("app.server.backups.device_info", new_callable=AsyncMock,
                   return_value={"will_encrypt": True}), \
             patch("app.server.backups.start_backup", return_value={"id": "job"}) as start:
            self.assertEqual(await backup_start("phone", BackupBody(items=["call_history"], password="secret")),
                             {"id": "job"})
            start.assert_called_once_with("phone", ["call_history"], "secret")

    async def test_password_check_runs_off_event_loop_before_backup(self):
        backups = Backups(None, lambda: None)
        main_thread = threading.get_ident()
        checked = []
        job = {}

        def check(udid, password):
            checked.append((threading.get_ident(), job["phase"], udid, password))

        backups._check_password = check
        backups._full_backup = AsyncMock(return_value="device")
        backups._make_snapshot = Mock(return_value={"id": "snapshot"})
        await backups._backup(job, "phone", ["contacts"], "password")
        self.assertNotEqual(checked[0][0], main_thread)
        self.assertEqual(checked[0][1:], ("verify", "phone", "password"))
        backups._full_backup.assert_awaited_once()
        self.assertEqual(job["snapshots"], [{"id": "snapshot"}])

    async def test_wrong_password_never_starts_backup(self):
        backups = Backups(None, lambda: None)
        backups._check_password = Mock(side_effect=BackupError("Wrong password"))
        backups._full_backup = AsyncMock()
        with self.assertRaises(BackupError):
            await backups._backup({}, "phone", ["contacts"], "wrong")
        backups._full_backup.assert_not_awaited()


if __name__ == "__main__":
    unittest.main()
