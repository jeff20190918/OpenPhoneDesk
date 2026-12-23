import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch

from app.music import MusicError, MusicManager


class MusicWifiRefreshTests(unittest.IsolatedAsyncioTestCase):
    async def test_wifi_retries_read_using_refreshed_address(self):
        devices = SimpleNamespace(
            devices={"phone": SimpleNamespace(connection="WiFi", wifi_address="192.0.2.2")},
            refresh_wifi_address=AsyncMock(return_value="192.0.2.2"),
        )
        music = MusicManager(devices)
        music._transport = AsyncMock(return_value=(True, "192.0.2.1"))
        music._read_catalog = AsyncMock(side_effect=[MusicError("disconnected"), {"tracks": []}])
        with patch("app.music.asyncio.sleep", new_callable=AsyncMock):
            self.assertEqual(await music.catalog("phone"), {"tracks": []})
        self.assertEqual([call.args[1] for call in music._read_catalog.await_args_list],
                         ["192.0.2.1", "192.0.2.2"])
        devices.refresh_wifi_address.assert_awaited_once_with("phone")

    async def test_usb_read_is_not_retried(self):
        music = MusicManager()
        music._transport = AsyncMock(return_value=(False, None))
        music._read_catalog = AsyncMock(side_effect=MusicError("disconnected"))
        with self.assertRaises(MusicError):
            await music.catalog("phone")
        music._read_catalog.assert_awaited_once_with("phone", None)

    async def test_wifi_retries_are_bounded(self):
        music = MusicManager()
        music._transport = AsyncMock(return_value=(True, "192.0.2.1"))
        music._read_catalog = AsyncMock(side_effect=MusicError("disconnected"))
        with patch("app.music.asyncio.sleep", new_callable=AsyncMock):
            with self.assertRaises(MusicError):
                await music.catalog("phone")
        self.assertEqual(music._read_catalog.await_count, 4)
