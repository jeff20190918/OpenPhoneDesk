import asyncio
import unittest
from unittest.mock import AsyncMock, Mock

from app.backups import BackupError, _BackupLink, _Mobilebackup2


class BackupSetupTests(unittest.IsolatedAsyncioTestCase):
    async def test_setup_timeout_reports_step(self):
        service = _Mobilebackup2.__new__(_Mobilebackup2)
        service.backup_job = {}

        async def slow():
            await asyncio.sleep(10)

        with self.assertRaisesRegex(BackupError, "timed out"):
            await service._prepare_step("Test setup", slow(), 0.01)
        self.assertEqual(service.backup_job["step"], "Test setup")

    async def test_first_response_is_observed_and_receiver_restored(self):
        service = _Mobilebackup2.__new__(_Mobilebackup2)
        service.backup_job = {"phase": "preparing"}
        link = Mock()
        link.receive_message = AsyncMock(return_value=["DLMessageUploadFiles"])
        original = link.receive_message

        async def loop():
            await link.receive_message()
            self.assertIs(link.receive_message, original)
            await link.receive_message()

        link.dl_loop = loop
        await _BackupLink(link, service).dl_loop()
        self.assertEqual(service.backup_job["phase"], "backup")
        self.assertIsNone(service.backup_job["step"])
        self.assertEqual(original.await_count, 2)

    async def test_untracked_service_has_no_timeout(self):
        service = _Mobilebackup2.__new__(_Mobilebackup2)
        service.backup_job = None
        self.assertEqual(await service._prepare_step("Test", asyncio.sleep(0, result=7), 0), 7)
