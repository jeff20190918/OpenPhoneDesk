"""Playable previews of iPhone videos.

The desktop app uses Qt WebEngine, which may lack H.264 and HEVC decoders.
Convert previews to streaming WebM (VP8/Opus) using the bundled ffmpeg.
The original file remains available separately for download and seeking.
"""

import asyncio
import json
import logging
import os
import shutil
import subprocess
from pathlib import Path
from typing import AsyncIterator, Awaitable, Callable, Optional
from urllib.parse import quote

from .i18n import _

log = logging.getLogger(__name__)

BROWSER_CODECS = {"h264"}  # played as is (seekable, no conversion)
# installer/iphone-manager.iss extracts the ffmpeg build to <app>/ffmpeg/<build name>/bin
BUNDLED = Path(__file__).resolve().parent.parent / "ffmpeg"


EXTRA_DIRS = ["/opt/homebrew/bin", "/usr/local/bin"]


def _exe(name: str) -> Optional[str]:
    for exe in sorted(BUNDLED.glob(f"*/bin/{name}.exe"), reverse=True):
        return str(exe)
    found = shutil.which(name)
    if found:
        return found
    for folder in EXTRA_DIRS:
        if (Path(folder) / name).is_file():
            return str(Path(folder) / name)
    return None


def available() -> bool:
    return _exe("ffmpeg") is not None and _exe("ffprobe") is not None


def _source(base: str, udid: str, path: str) -> str:
    return f"{base}/api/devices/{udid}/file?path={quote(path, safe='')}"


async def probe(base: str, udid: str, path: str) -> dict:
    return await probe_url(_source(base, udid, path))


async def probe_url(url: str) -> dict:
    proc = await asyncio.create_subprocess_exec(
        _exe("ffprobe") or "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "stream=codec_name,width,height:format=duration", "-of", "json", url,
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL,
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
    out, _err = await asyncio.wait_for(proc.communicate(), 30)
    data = json.loads(out or b"{}")
    stream = (data.get("streams") or [{}])[0]
    codec = stream.get("codec_name")
    return {"codec": codec, "width": stream.get("width"), "height": stream.get("height"),
            "duration": float(data.get("format", {}).get("duration") or 0),
            "direct": codec in BROWSER_CODECS}


def stream(base: str, udid: str, path: str, start: float = 0,
           gone: Optional[Callable[[], Awaitable[bool]]] = None) -> AsyncIterator[bytes]:
    return stream_url(_source(base, udid, path), start, gone)


async def stream_url(url: str, start: float = 0,
                     gone: Optional[Callable[[], Awaitable[bool]]] = None) -> AsyncIterator[bytes]:
    """Stream a WebM preview and stop ffmpeg when the browser leaves."""
    args = [_exe("ffmpeg") or "ffmpeg", "-hide_banner", "-v", "error"]
    if start > 0:
        args += ["-ss", f"{start:.2f}"]
    args += ["-i", url, "-map", "0:v:0", "-map", "0:a:0?",
             "-vf", "fps=30,scale=-2:'min(720,ih)':flags=fast_bilinear,format=yuv420p",
             "-c:v", "libvpx", "-deadline", "realtime", "-cpu-used", "6",
             "-b:v", "2M", "-g", "30", "-c:a", "libopus", "-b:a", "96k",
             "-f", "webm", "-cluster_time_limit", "1000", "pipe:1"]
    proc = await asyncio.create_subprocess_exec(
        *args, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
    assert proc.stdout is not None and proc.stderr is not None
    errors = asyncio.create_task(proc.stderr.read())
    sent = False
    try:
        while chunk := await proc.stdout.read(256 * 1024):
            if gone is not None and await gone():
                return
            sent = True
            yield chunk
        code = await proc.wait()
        err = (await errors).decode("utf-8", "replace").strip()
        if code or not sent:
            log.warning("WebM preview failed (%s): %s", code, err[-500:])
            raise RuntimeError(_("ffmpeg couldn't convert this video"))
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
        if not errors.done():
            errors.cancel()
        await asyncio.gather(errors, return_exceptions=True)
