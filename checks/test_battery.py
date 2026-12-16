import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch

from app.battery import battery_values, read_battery


class BatteryTests(unittest.IsolatedAsyncioTestCase):
    def test_levels_are_bounded(self):
        self.assertEqual(battery_values(0, False)["level"], 0)
        self.assertEqual(battery_values(100, True)["level"], 100)
        for value in (None, True, -1, 101, "80", float("nan")):
            self.assertIsNone(battery_values(value, None)["level"])

    async def test_usb_diagnostics_and_close(self):
        lockdown = SimpleNamespace(close=AsyncMock())
        service = SimpleNamespace(get_battery_info=AsyncMock(
            return_value=SimpleNamespace(level=42, is_charging=True, fully_charged=False)))
        context = AsyncMock()
        context.__aenter__.return_value = service
        with patch("app.battery.create_using_usbmux", AsyncMock(return_value=lockdown)), \
             patch("app.battery.DiagnosticsService", return_value=context):
            result = await read_battery(SimpleNamespace(connection="USB", udid="test"))
        self.assertEqual(result, {"level": 42, "charging": True, "full": False})
        lockdown.close.assert_awaited_once()

    async def test_usb_falls_back_to_lockdown(self):
        lockdown = SimpleNamespace(close=AsyncMock(), get_value=AsyncMock(
            return_value={"BatteryCurrentCapacity": 73, "BatteryIsCharging": False}))
        with patch("app.battery.create_using_usbmux", AsyncMock(return_value=lockdown)), \
             patch("app.battery.DiagnosticsService", side_effect=RuntimeError()):
            result = await read_battery(SimpleNamespace(connection="USB", udid="test"))
        self.assertEqual(result["level"], 73)
        self.assertFalse(result["charging"])
        lockdown.close.assert_awaited_once()

    async def test_wifi_does_not_close_shared_session(self):
        lockdown = SimpleNamespace(close=AsyncMock())
        with patch("app.battery.DiagnosticsService", side_effect=RuntimeError()):
            result = await read_battery(SimpleNamespace(connection="WiFi", lockdown=lockdown))
        self.assertIsNone(result["level"])
        lockdown.close.assert_not_awaited()


if __name__ == "__main__":
    unittest.main()
