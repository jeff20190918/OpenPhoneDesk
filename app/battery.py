"""Read the current battery state without changing device settings."""

import asyncio
import logging
from typing import Any

from pymobiledevice3.lockdown import create_using_usbmux
from pymobiledevice3.services.diagnostics import DiagnosticsService

from .device import DeviceEntry

log = logging.getLogger(__name__)


def battery_values(level: Any, charging: Any, full: Any = None) -> dict[str, Any]:
    valid = isinstance(level, (int, float)) and not isinstance(level, bool) and 0 <= level <= 100
    return {
        "level": round(level) if valid else None,
        "charging": charging if isinstance(charging, bool) else None,
        "full": full if isinstance(full, bool) else None,
    }


async def read_battery(entry: DeviceEntry) -> dict[str, Any]:
    """Use a separate USB session when possible. Wi-Fi uses the existing trusted session."""
    unknown = battery_values(None, None)
    owned = entry.connection == "USB"
    lockdown = None
    try:
        if owned:
            lockdown = await asyncio.wait_for(
                create_using_usbmux(serial=entry.udid, connection_type="USB"), 12
            )
        else:
            lockdown = entry.lockdown
        if lockdown is None:
            return unknown

        try:
            async with DiagnosticsService(lockdown) as diagnostics:
                info = await asyncio.wait_for(diagnostics.get_battery_info(), 6)
            if info is not None:
                result = battery_values(info.level, info.is_charging, info.fully_charged)
                if result["level"] is not None:
                    return result
        except Exception as exc:
            log.debug("Battery diagnostics unavailable (%s)", type(exc).__name__)

        # Avoid cancelling requests on the shared Wi-Fi lockdown stream.
        if owned:
            values = await asyncio.wait_for(
                lockdown.get_value(domain="com.apple.mobile.battery"), 5
            )
            if isinstance(values, dict):
                return battery_values(values.get("BatteryCurrentCapacity"),
                                      values.get("BatteryIsCharging"),
                                      values.get("BatteryIsFullyCharged"))
    except Exception as exc:
        log.debug("Battery read unavailable (%s)", type(exc).__name__)
    finally:
        if owned and lockdown is not None:
            try:
                await asyncio.wait_for(lockdown.close(), 3)
            except Exception:
                pass
    return unknown
