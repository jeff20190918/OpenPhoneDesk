import asyncio
import tempfile
from pathlib import Path
import unittest
from types import SimpleNamespace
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
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        patcher = patch("app.device.DATA_DIR", Path(directory.name))
        patcher.start()
        self.addCleanup(patcher.stop)

    async def test_known_paired_address_reconnects_without_bonjour(self):
        manager = DeviceManager()
        manager._known_wifi = {"test-device": "192.0.2.1"}
        client = Lockdown()
        client.paired = True
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])), \
             patch("app.device.get_mobdev2_lockdowns", no_devices), \
             patch("app.device.create_using_mobdev2", new=AsyncMock(return_value=client)) as connect:
            devices = await manager.list_devices(scan_wifi=True)
        self.assertEqual(devices[0]["connection"], "WiFi")
        connect.assert_awaited_once_with(hostname="192.0.2.1", udid="test-device")
        await manager.close_all()

    async def test_known_address_rejects_wrong_device(self):
        manager = DeviceManager()
        manager._known_wifi = {"test-device": "192.0.2.1"}
        client = Lockdown()
        client.paired = True
        client.udid = "other-device"
        with patch("app.device.create_using_mobdev2", new=AsyncMock(return_value=client)):
            await manager._reconnect_known_wifi({}, set())
        self.assertFalse(manager._wifi_lockdowns)
        client.aclose.assert_awaited_once()

    def manager(self, client):
        manager = DeviceManager()
        manager.devices[client.udid] = DeviceEntry(client.udid, "WiFi", lockdown=client)
        manager._wifi_lockdowns[client.udid] = client
        return manager

    async def test_wifi_state_survives_optional_disk_timeout(self):
        client = Lockdown()
        calls = []

        async def read(domain=None, key=None):
            calls.append((domain, key))
            if domain == "com.apple.disk_usage":
                raise asyncio.TimeoutError()
            return True

        client.get_value = read
        replacement = Lockdown()
        manager = DeviceManager()
        entry = DeviceEntry(client.udid, "USB")
        with patch.object(manager, "_connect", new=AsyncMock(side_effect=[client, replacement])):
            await manager._ensure_lockdown(entry)
        self.assertTrue(entry.info["wifi_enabled"])
        self.assertEqual(calls[0], ("com.apple.mobile.wireless_lockdown", "EnableWifiConnections"))
        client.aclose.assert_awaited_once()

    async def test_usb_removal_promotes_retained_wifi_during_cooldown(self):
        usb, wifi = Lockdown("USB"), Lockdown("Wi-Fi")
        manager = DeviceManager()
        manager.devices[usb.udid] = DeviceEntry(usb.udid, "USB", lockdown=usb, devid=1)
        mux = SimpleNamespace(serial=usb.udid, is_usb=True, devid=1)
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[mux])), \
             patch("app.device.get_mobdev2_lockdowns", discovery(wifi)):
            first = await manager.list_devices(scan_wifi=True)
        self.assertEqual(first[0]["connection"], "USB")
        self.assertIs(manager._wifi_lockdowns[usb.udid], wifi)
        wifi.aclose.assert_not_awaited()
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])), \
             patch("app.device.get_mobdev2_lockdowns", no_devices):
            second = await manager.list_devices(scan_wifi=True)
        self.assertEqual(second[0]["connection"], "WiFi")
        self.assertIs(manager.devices[usb.udid].lockdown, wifi)
        usb.aclose.assert_awaited()
        await manager.close_all()

    async def test_unreachable_retained_wifi_is_not_promoted(self):
        usb, wifi = Lockdown("USB"), Lockdown(failure=ConnectionError("unreachable"))
        manager = DeviceManager()
        manager.devices[usb.udid] = DeviceEntry(usb.udid, "USB", lockdown=usb)
        manager._wifi_lockdowns[usb.udid] = wifi
        with patch("app.device.usbmux.list_devices", new=AsyncMock(return_value=[])), \
             patch("app.device.get_mobdev2_lockdowns", no_devices):
            self.assertEqual(await manager.list_devices(scan_wifi=True), [])
        wifi.aclose.assert_awaited()
        await manager.close_all()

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
