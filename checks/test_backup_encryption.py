import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, MagicMock, PropertyMock, patch

from app.backups import BackupError, Backups, _is_bad_backup_password


class BackupEncryptionTests(unittest.IsolatedAsyncioTestCase):
    def test_recognizes_device_password_error(self):
        self.assertTrue(_is_bad_backup_password(Exception(
            "The device reported an error: {'ErrorCode': 207, 'ErrorDescription': 'Invalid password (MBErrorDomain/207)'}")))
        self.assertFalse(_is_bad_backup_password(Exception("Connection closed")))

    async def test_existing_encryption_is_not_overwritten(self):
        backups = Backups(None, lambda: None)
        backups.device_info = AsyncMock(return_value={"will_encrypt": True})
        with self.assertRaisesRegex(BackupError, "status has changed"):
            await backups.set_encryption("phone", True, "new")

    async def test_device_rejection_is_translated(self):
        backups = Backups(None, lambda: None)
        backups.device_info = AsyncMock(return_value={"will_encrypt": True})
        backups.devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        service = MagicMock()
        service.change_password = AsyncMock(side_effect=Exception("Invalid password (MBErrorDomain/207)"))
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        with tempfile.TemporaryDirectory() as folder, patch("app.backups.Mobilebackup2Service", return_value=context):
            with patch.object(Backups, "root", new_callable=PropertyMock,
                              return_value=Path(folder)):
                with self.assertRaisesRegex(BackupError, "Wrong backup password"):
                    await backups.set_encryption("phone", False, "wrong")
        service.change_password.assert_awaited_once_with(Path(folder), old="wrong")
