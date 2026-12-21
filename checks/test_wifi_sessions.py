import asyncio
import unittest
from unittest.mock import AsyncMock, patch

from app.device import DeviceEntry, DeviceManager


class Lockdown:
    def __init__(self, name="Phone", failure=None):
        self.udid = "test-device"
        self.all_values = {"DeviceName": name}
        self._request = AsyncMock()
        self.aclose = AsyncMock()
        self.failure = failure

    async def get_value(self, domain=None, key=None):
        if self.failure:
            raise self.failure
        if key == "DeviceName":
            return self.all_values["DeviceName"]
        return {} if domain and key is None else True


async def no_devices(**kwargs):
    if False:
        yield None


def discovery(client):
    async def scan(**kwargs):
        yield "192.0.2.1", client
    return scan


class WifiSessionTests(unittest.IsolatedAsyncioTestCase):
    def manager(self, client):
        manager = DeviceManager()
        manager.devices[client.udid] = DeviceEntry(client.udid, "WiFi", lockdown=client)
        manager._wifi_lockdowns[client.udid] = client
        return manager

    async def test_missing_bonjour_does_not_close_healthy_session(self):
        client = Lockdown()
        manager = self.manager(client)
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])), \
             patch("app.device.get_mobdev2_lockdowns", no_devices):
            result = await manager.list_devices(scan_wifi=True)
        self.assertEqual(result[0]["connection"], "WiFi")
        self.assertIs(manager.devices[client.udid].lockdown, client)
        client.aclose.assert_not_awaited()

    async def test_failed_probe_replaces_session_from_discovery(self):
        old = Lockdown(failure=ConnectionError("disconnected"))
        new = Lockdown("Reconnected")
        manager = self.manager(old)
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])), \
             patch("app.device.get_mobdev2_lockdowns", discovery(new)):
            result = await manager.list_devices(scan_wifi=True)
        old.aclose.assert_awaited()
        self.assertIs(manager.devices[old.udid].lockdown, new)
        self.assertEqual(result[0]["name"], "Reconnected")

    async def test_busy_session_is_not_probed_or_closed(self):
        client = Lockdown(failure=ConnectionError("must not probe"))
        manager = self.manager(client)
        async with manager.devices[client.udid].lockdown_request_lock:
            with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])):
                result = await manager.list_devices()
        self.assertEqual(result[0]["connection"], "WiFi")
        client.aclose.assert_not_awaited()


if __name__ == "__main__":
    unittest.main()
