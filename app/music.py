"""Native Music catalogue access and interactive Rustunes operations."""

import asyncio
import json
import logging
import os
import re
import shutil
import subprocess
import time
import uuid
from pathlib import Path
from typing import Any

from . import system
from .windows_private import ensure_music_permissions

log = logging.getLogger(__name__)
ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "native-music" / "bin"
UPLOADS = system.private_data_dir() / "music-uploads"
PREVIEWS = system.private_data_dir() / "music-previews"
SUBPROCESS_LINE_LIMIT = 16 * 1024 * 1024
TRACK_ID = re.compile(r"^[0-9a-fA-F]{1,16}$")


def _subprocess_options() -> dict[str, int]:
    return {"creationflags": subprocess.CREATE_NO_WINDOW} if os.name == "nt" else {}


class MusicError(RuntimeError):
    pass


def _error_text(value: Any) -> str:
    if isinstance(value, dict):
        parts = [str(value.get("message") or "").strip()]
        causes = value.get("causes")
        if isinstance(causes, list):
            parts.extend(str(cause).strip() for cause in causes if cause)
        return "\n".join(part for part in parts if part)
    return str(value).strip() if value else ""


def _blocked_report_text(report: Any) -> str:
    if not isinstance(report, dict):
        return ""
    reasons: list[str] = []
    translations = {
        "audio_index_incomplete_or_unsupported_catalog": "音訊索引不完整或曲庫結構不受支援",
        "track_unavailable": "歌曲目前不可用",
        "track_type_unsupported": "歌曲類型不受支援",
        "track_permanent_path_absent": "找不到歌曲在 iPhone 上的檔案路徑",
        "global_precondition_failed": "整體安全條件未通過",
        "outstanding_prepared_requires_resolution": "前次未完成的操作需要先處理",
        "outstanding_started_requires_reconciliation": "前次已開始的操作需要先核對",
    }

    def add(values: Any) -> None:
        if isinstance(values, list):
            for value in values:
                text = str(value).strip()
                if text:
                    reasons.append(translations.get(text, text))

    proposal = report.get("proposal")
    if isinstance(proposal, dict):
        add(proposal.get("blockers"))
        tracks = proposal.get("tracks")
        if isinstance(tracks, list):
            for track in tracks:
                if not isinstance(track, dict) or track.get("decision") != "blocked":
                    continue
                title = str(track.get("title") or track.get("track_id") or "選取歌曲")
                track_reasons = track.get("reasons")
                if isinstance(track_reasons, list) and track_reasons:
                    detail = ", ".join(translations.get(str(item), str(item)) for item in track_reasons)
                    add([f"{title}：{detail}"])
        add(report.get("batch_blockers"))
    add(report.get("blockers"))
    sequence = report.get("sql_sequence_preview")
    if isinstance(sequence, dict):
        add(sequence.get("blockers"))
        steps = sequence.get("steps")
        if isinstance(steps, list):
            for step in steps:
                if isinstance(step, dict):
                    add(step.get("blockers"))
    playlists = report.get("playlists")
    if isinstance(playlists, dict):
        add(playlists.get("blockers"))
    unique = list(dict.fromkeys(reasons))
    return "安全檢查阻擋：" + "；".join(unique[:8]) if unique else ""


class MusicManager:
    def __init__(self, devices: Any = None) -> None:
        self.devices = devices
        self.jobs: dict[str, dict[str, Any]] = {}
        self._confirmations: dict[str, asyncio.Event] = {}
        self._tasks: set[asyncio.Task] = set()
        self._replacement_plans: dict[str, dict[str, Any]] = {}
        self._playlist_plans: dict[str, dict[str, Any]] = {}

    @staticmethod
    def _binary(name: str) -> Path:
        path = BIN / name
        if not path.is_file():
            raise MusicError(f"找不到音樂後端：{path}")
        return path

    async def _transport(self, udid: str) -> tuple[bool, str | None]:
        if self.devices is None:
            return False, None
        entry = self.devices.devices.get(udid)
        # Refresh a possibly stale USB snapshot before a music command. A Wi-Fi
        # entry must be left alone because a USB-only scan would drop it.
        if entry is None or entry.connection == "USB":
            await self.devices.list_devices()
            entry = self.devices.devices.get(udid)
            if entry is None:
                await self.devices.list_devices(scan_wifi=True)
                entry = self.devices.devices.get(udid)
        if entry is None:
            entry = await self.devices.get(udid)
        if entry.connection != "WiFi":
            return False, None
        if not entry.wifi_address:
            await self.devices.list_devices(scan_wifi=True)
            entry = await self.devices.get(udid)
        if not entry.wifi_address:
            raise MusicError("裝置透過 Wi-Fi 顯示連線，但尚未取得音樂傳輸位址；請重新掃描 Wi-Fi 裝置")
        return True, entry.wifi_address

    def _environment(self, wifi_address: str | None = None) -> dict[str, str]:
        environment = os.environ.copy()
        ffmpeg = ROOT / "ffmpeg" / "bin"
        if os.name == "nt" and (ffmpeg / "ffmpeg.exe").is_file():
            environment["PATH"] = os.pathsep.join((str(ffmpeg), environment.get("PATH", "")))
        if wifi_address:
            environment["OPENPHONEDESK_WIFI_ADDRESS"] = wifi_address
            if os.name == "nt":
                environment["RUSTUNES_PAIRING_RECORDS"] = str(
                    Path(os.environ.get("ProgramData", r"C:\ProgramData")) / "Apple" / "Lockdown"
                )
        return environment

    async def _catalog_process(self, udid: str) -> dict[str, Any]:
        wifi, address = await self._transport(udid)
        attempts = 4 if wifi else 1
        for attempt in range(attempts):
            try:
                return await self._read_catalog(udid, address)
            except MusicError:
                if attempt + 1 == attempts:
                    raise
                log.warning("Wi-Fi music catalogue read failed; retrying (%s/%s)", attempt + 1, attempts)
                await asyncio.sleep(min(2 ** attempt, 4))
                # Rediscover the same phone without changing or resending a write.
                if self.devices is not None:
                    await self.devices.refresh_wifi_address(udid)
                    entry = self.devices.devices.get(udid)
                    if entry and entry.connection == "WiFi" and entry.wifi_address:
                        address = entry.wifi_address
        raise MusicError("讀取 iPhone 音樂曲庫失敗")

    async def _read_catalog(self, udid: str, address: str | None) -> dict[str, Any]:
        if address:
            from .music_wifi_catalog import capture_wifi_catalog, catalog_temp_directory

            lockdown = self.devices._wifi_lockdowns.get(udid) if self.devices else None
            if lockdown is None and self.devices:
                entry = self.devices.devices.get(udid)
                if entry and entry.connection == "WiFi":
                    lockdown = entry.lockdown
            if lockdown is None:
                raise MusicError("找不到已配對的 Wi-Fi 工作階段，請重新掃描裝置")
            try:
                with catalog_temp_directory() as folder:
                    await capture_wifi_catalog(lockdown, Path(folder))
                    return await self._catalog_command("--music-catalog-snapshot", folder)
            except MusicError:
                raise
            except Exception as exc:
                raise MusicError(f"Wi-Fi 曲庫讀取失敗（{type(exc).__name__}）；手機資料未變更") from exc
        return await self._catalog_command("--music-catalog", udid)

    async def _catalog_command(self, *args: str) -> dict[str, Any]:
        proc = await asyncio.create_subprocess_exec(
            str(self._binary("opendesk-music.exe")), *args,
            stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
            env=self._environment(), **_subprocess_options(),
        )
        try:
            out, err = await asyncio.wait_for(proc.communicate(), timeout=100)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            raise MusicError("讀取 iPhone 音樂曲庫逾時（100 秒）；手機資料未變更")
        try:
            data = json.loads(out.decode("utf-8-sig"))
        except (UnicodeDecodeError, json.JSONDecodeError) as e:
            raise MusicError(f"音樂後端未回傳有效曲庫資料：{e}") from e
        if proc.returncode or not data.get("ok"):
            raise MusicError(data.get("error") or err.decode("utf-8", "replace")[-2000:] or "讀取曲庫失敗")
        for track in data.get("tracks", []):
            sync_id = int(track.get("sync_id", 0))
            track["id"] = f"{sync_id:016x}"
        return data

    async def catalog(self, udid: str) -> dict[str, Any]:
        return await self._catalog_process(udid)

    async def plan_replacement(self, udid: str, track: str, source_path: Path) -> dict[str, Any]:
        _wifi, address = await self._transport(udid)
        proc = await asyncio.create_subprocess_exec(
            str(self._binary("opendesk-music.exe")), "--plan-audio-replacement", udid,
            track_id(track), str(source_path), stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE, env=self._environment(address), **_subprocess_options(),
        )
        try:
            out, err = await asyncio.wait_for(proc.communicate(), timeout=180)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            raise MusicError("替換預覽逾時；iPhone 未變更")
        try:
            plan = json.loads(out.decode("utf-8-sig"))
        except (UnicodeDecodeError, json.JSONDecodeError) as e:
            raise MusicError(f"替換預覽沒有有效結果：{err.decode('utf-8', 'replace')[-1500:]}") from e
        if proc.returncode or not plan.get("ok"):
            raise MusicError(plan.get("error") or "替換預覽失敗")
        token = str(plan.get("transactionToken", ""))
        if not token:
            raise MusicError("替換預覽未產生交易識別碼")
        self._replacement_plans[token] = {"udid": udid, "track": track_id(track), "source": str(source_path), "plan": plan}
        return plan

    async def plan_playlist_edit(self, udid: str, playlist: str, name: str, ids: list[str]) -> dict[str, Any]:
        _wifi, address = await self._transport(udid)
        request = {"name": name, "trackIds": [track_id(value) for value in ids]}
        request_json = json.dumps(request, ensure_ascii=False, separators=(",", ":"))
        proc = await asyncio.create_subprocess_exec(
            str(self._binary("opendesk-music.exe")), "--plan-playlist-edit", udid,
            track_id(playlist), request_json, stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE, env=self._environment(address), **_subprocess_options(),
        )
        try:
            out, err = await asyncio.wait_for(proc.communicate(), timeout=180)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            raise MusicError("播放清單預覽逾時；iPhone 未變更")
        try:
            plan = json.loads(out.decode("utf-8-sig"))
        except (UnicodeDecodeError, json.JSONDecodeError) as e:
            raise MusicError(f"播放清單預覽沒有有效結果：{err.decode('utf-8', 'replace')[-1500:]}") from e
        if proc.returncode or not plan.get("ok"):
            raise MusicError(plan.get("error") or "播放清單預覽失敗")
        token = str(plan.get("transactionToken", ""))
        if not token:
            raise MusicError("播放清單預覽未產生交易識別碼")
        self._playlist_plans[token] = {
            "udid": udid, "playlist": track_id(playlist), "request": request,
            "request_json": request_json, "plan": plan,
        }
        return plan

    def start_replacement(self, udid: str, token: str, backup_dir: Path) -> dict[str, Any]:
        preview = self._replacement_plans.get(token)
        if not preview or preview["udid"] != udid:
            raise MusicError("替換預覽已失效，請重新預覽")
        backup_dir.parent.mkdir(parents=True, exist_ok=True)
        return self.start(
            udid, "replace", "--apply-audio-replacement", udid, preview["track"],
            preview["source"], str(backup_dir), token, "--experimental-ios-27-3-beta",
            binary="opendesk-music.exe",
        )

    def start_playlist_edit(self, udid: str, token: str, backup_dir: Path) -> dict[str, Any]:
        preview = self._playlist_plans.get(token)
        if not preview or preview["udid"] != udid:
            raise MusicError("播放清單預覽已失效，請重新預覽")
        backup_dir.parent.mkdir(parents=True, exist_ok=True)
        job = self.start(
            udid, "playlist_edit", "--apply-playlist-edit", udid, preview["playlist"],
            preview["request_json"], str(backup_dir), token, "--experimental-ios-27-3-beta",
            binary="opendesk-music.exe",
        )
        self.jobs[job["id"]]["_playlist_token"] = token
        return job

    async def save_uploads(self, uploads: list[Any]) -> Path:
        if not uploads:
            raise MusicError("請先選取音樂檔")
        await asyncio.to_thread(ensure_music_permissions, UPLOADS, tree=True)
        UPLOADS.mkdir(parents=True, exist_ok=True)
        folder = UPLOADS / uuid.uuid4().hex
        folder.mkdir()
        try:
            for index, upload in enumerate(uploads, 1):
                suffix = Path(upload.filename or "track").suffix.lower()
                if suffix not in {".mp3", ".m4a", ".m4b", ".aac", ".flac", ".wav", ".aif", ".aiff", ".alac"}:
                    raise MusicError("音樂格式不支援；請選 MP3、M4A、AAC、FLAC、WAV 或 AIFF")
                original_name = (upload.filename or "track").replace("\\", "/").rsplit("/", 1)[-1]
                safe_name = re.sub(r'[\x00-\x1f<>:"/\\|?*]+', "_", original_name).strip(" .")
                if not safe_name:
                    safe_name = f"track{suffix}"
                if len(safe_name) > 180:
                    safe_name = safe_name[:180]
                target = folder / f"{index:04d}-{safe_name}"
                size = 0
                with target.open("wb") as stream:
                    while chunk := await upload.read(4 * 1024 * 1024):
                        size += len(chunk)
                        stream.write(chunk)
                if not size:
                    raise MusicError("選取的音樂檔是空的")
        except Exception:
            shutil.rmtree(folder, ignore_errors=True)
            raise
        return folder

    def start(self, udid: str, action: str, *args: str, binary: str = "rustunes.exe") -> dict[str, Any]:
        job_id = uuid.uuid4().hex
        job: dict[str, Any] = {
            "id": job_id, "kind": "music", "action": action, "status": "running",
            "phase": "starting", "progress": None, "file_progress": [], "confirmation": None, "events": [],
            "started_at": time.time(), "last_event_at": time.time(),
        }
        self.jobs[job_id] = job
        task = asyncio.create_task(self._run(job, udid, action, binary, *args))
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)
        return self.public(job)

    def start_preview(self, udid: str, track: str) -> dict[str, Any]:
        PREVIEWS.mkdir(parents=True, exist_ok=True)
        for folder in PREVIEWS.iterdir():
            try:
                if folder.is_dir() and time.time() - folder.stat().st_mtime > 24 * 60 * 60:
                    shutil.rmtree(folder)
            except OSError:
                log.warning("could not prune music preview %s", folder)
        output = PREVIEWS / uuid.uuid4().hex
        job = self.start(
            udid, "preview", "--export-music-track", udid, track_id(track), str(output),
            binary="opendesk-music.exe",
        )
        self.jobs[job["id"]]["_preview_dir"] = str(output)
        return job

    async def _run(self, job: dict[str, Any], udid: str, action: str, binary: str, *args: str) -> None:
        proc = None
        started = time.monotonic()
        last_logged_phase = None
        last_progress_log = started
        returncode = None
        try:
            wifi, address = await self._transport(udid)
            command = [str(self._binary(binary))]
            environment = self._environment(address)
            if binary == "rustunes.exe":
                if wifi and address:
                    command.extend(["--wifi-address", address])
                elif wifi:
                    command.append("--wifi")
                command.extend(["--device", udid, "--message-format", "json"])
                from .system import DATA_DIR

                if not environment.get("HOME"):
                    environment["HOME"] = str(Path.home())
                state_root = environment.get("XDG_STATE_HOME")
                if not state_root or not Path(state_root).is_absolute():
                    legacy_state = DATA_DIR / "state"
                    state_root = str(
                        legacy_state if (legacy_state / "rustunes").exists()
                        else system.private_data_dir() / "state"
                    )
                    environment["XDG_STATE_HOME"] = state_root
                state_path = Path(state_root)
                managed_states = (DATA_DIR / "state", system.private_data_dir() / "state")
                if state_path in managed_states:
                    await asyncio.to_thread(ensure_music_permissions, state_path)
                    rustunes_state = state_path / "rustunes"
                    if rustunes_state.exists():
                        await asyncio.to_thread(ensure_music_permissions, rustunes_state, tree=True)
                if UPLOADS.exists():
                    await asyncio.to_thread(ensure_music_permissions, UPLOADS, tree=True)
                private_state = Path(state_root) / "rustunes"
                environment["TEMP"] = str(private_state)
                environment["TMP"] = str(private_state)
            command.extend(args)
            proc = await asyncio.create_subprocess_exec(
                *command, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE, env=environment, limit=SUBPROCESS_LINE_LIMIT,
                **_subprocess_options(),
            )
            job["phase"] = "connecting"
            stderr_task = asyncio.create_task(proc.stderr.read())
            while line := await proc.stdout.readline():
                try:
                    event = json.loads(line.decode("utf-8", "replace"))
                except json.JSONDecodeError:
                    job["events"].append(line.decode("utf-8", "replace").strip()[-500:])
                    job["last_event_at"] = time.time()
                    continue
                if len(job["events"]) > 40:
                    del job["events"][:-20]
                event_type = event.get("type")
                job["last_event_at"] = time.time()
                job["last_event_type"] = event_type or "message"
                if event_type == "phase":
                    job["phase"] = event.get("phase") or "running"
                    job["message"] = event.get("message")
                    if job["phase"] != last_logged_phase:
                        log.info("music job phase action=%s phase=%s", action, job["phase"])
                        last_logged_phase = job["phase"]
                elif event_type == "progress":
                    job["progress"] = {k: v for k, v in event.items() if k not in ("seq", "elapsed_ms", "type", "schema")}
                    job["phase"] = event.get("phase") or ("export" if event.get("title") else job.get("phase"))
                    current = event.get("current")
                    source_path = current.get("path") if isinstance(current, dict) else None
                    if source_path and event.get("phase") in {"add", "insert"}:
                        name = Path(str(source_path)).name
                        item = next((item for item in job["file_progress"] if item["name"] == name), None)
                        if item is None:
                            item = {"name": name, "status": "queued", "started_done": int(event.get("done") or 0)}
                            job["file_progress"].append(item)
                        if event.get("phase") == "insert":
                            item["status"] = "uploading"
                            item["bytes_done"] = current.get("bytes_done")
                            item["bytes_total"] = current.get("bytes_total")
                        elif int(event.get("done") or 0) > item["started_done"]:
                            item["status"] = "verified"
                    if time.monotonic() - last_progress_log >= 30:
                        progress = job["progress"]
                        log.info(
                            "music job progress action=%s phase=%s done=%s total=%s",
                            action, job.get("phase"), progress.get("done"), progress.get("total"),
                        )
                        last_progress_log = time.monotonic()
                elif event_type == "notice":
                    message = str(event.get("message") or "").strip()
                    if message:
                        job["message"] = message
                        if event.get("level") == "warning":
                            job["warning"] = message
                    if event.get("code") == "cache_counts":
                        cache = str(event.get("cache") or "")
                        if cache == "fingerprints":
                            job["cache_counts"] = {
                                "reused": int(event.get("reused") or 0),
                                "stored": int(event.get("stored") or 0),
                            }
                            log.info(
                                "music fingerprint cache action=%s reused=%s stored=%s",
                                action, job["cache_counts"]["reused"], job["cache_counts"]["stored"],
                            )
                elif event_type == "confirm":
                    gate = asyncio.Event()
                    self._confirmations[job["id"]] = gate
                    job["confirmation"] = event
                    job["status"] = "awaiting_confirmation"
                    try:
                        await asyncio.wait_for(gate.wait(), timeout=10 * 60)
                    except asyncio.TimeoutError:
                        job["status"] = "cancelled"
                        job["error"] = "確認逾時，已取消；尚未執行裝置寫入。"
                        proc.stdin.write(b"no\n")
                        await proc.stdin.drain()
                    finally:
                        self._confirmations.pop(job["id"], None)
                    if job["status"] == "cancelled":
                        job["confirmation"] = None
                        continue
                    answer = "yes\n" if job.pop("_answer", False) else "no\n"
                    proc.stdin.write(answer.encode("ascii"))
                    await proc.stdin.drain()
                    job["confirmation"] = None
                    job["status"] = "running"
                    job["phase"] = "executing" if answer.startswith("yes") else "cancelling"
                elif event_type == "result":
                    job["result"] = {k: v for k, v in event.items() if k not in ("seq", "elapsed_ms", "type", "schema")}
                    for skipped in event.get("skipped", []):
                        if not isinstance(skipped, dict) or not skipped.get("path"):
                            continue
                        name = Path(str(skipped["path"])).name
                        item = next((item for item in job["file_progress"] if item["name"] == name), None)
                        if item is None:
                            item = {"name": name, "started_done": 0}
                            job["file_progress"].append(item)
                        item.update(status="skipped", reason=skipped.get("reason"))
                    error = _error_text(event.get("error"))
                    if event.get("ok") is False:
                        job["error"] = error or job.get("warning") or "音樂操作未完成"
                    if event.get("outcome") == "blocked":
                        job["status"] = "blocked"
                        job["phase"] = "blocked"
                        job["error"] = error or _blocked_report_text(job.get("report")) or job.get("warning") or "安全檢查未允許這項音樂操作；請查看操作訊息。"
                    if event.get("outcome") in {"cancelled", "declined"}:
                        job["status"] = "cancelled"
                    elif error:
                        job["error"] = error
                elif event_type == "report":
                    job["report"] = event.get("report", event.get("data", event))
                elif event.get("ok") is not None:
                    job["result"] = event
                    if not event.get("ok"):
                        job["error"] = _error_text(event.get("error")) or job.get("warning") or "音樂操作失敗"
            stderr = await stderr_task
            returncode = await proc.wait()
            if job["status"] == "cancelled":
                return
            if job["status"] == "blocked":
                return
            if returncode == 0:
                job["status"] = "done"
                job["phase"] = "done"
            else:
                job["status"] = "error"
                text = stderr.decode("utf-8", "replace").strip()
                job["error"] = job.get("error") or (text[-3000:] if text else f"Rustunes 結束碼 {returncode}")
        except Exception as e:
            log.exception("music operation failed: %s", action)
            job["status"] = "error"
            job["error"] = f"{type(e).__name__}: {e}"
        finally:
            job["finished_at"] = time.time() if job["status"] != "running" else None
            if job["status"] != "running":
                log.info(
                    "music job finished action=%s status=%s phase=%s returncode=%s duration=%.1fs",
                    action, job["status"], job.get("phase"), returncode,
                    time.monotonic() - started,
                )
                if action == "metadata" and job["status"] == "error":
                    log.error(
                        "music metadata edit failed phase=%s returncode=%s details=%s",
                        job.get("phase"), returncode, job.get("error") or "no error details",
                    )
            if proc and proc.returncode is None:
                proc.kill()
                await proc.wait()
            upload = job.pop("_upload", None)
            if upload:
                path = Path(upload)
                if job["status"] == "done":
                    shutil.rmtree(path, ignore_errors=True) if path.is_dir() else path.unlink(missing_ok=True)
                else:
                    job["retained_upload"] = str(path)
                    log.warning(
                        "music upload retained for recovery action=%s status=%s path=%s",
                        action, job["status"], path,
                    )
            token = job.pop("_replacement_token", None)
            if token:
                self.discard_replacement(token)
            token = job.pop("_playlist_token", None)
            if token:
                self._playlist_plans.pop(token, None)

    def discard_replacement(self, token: str) -> None:
        preview = self._replacement_plans.pop(token, None)
        if preview:
            upload_dir = preview.get("upload_dir")
            if upload_dir:
                shutil.rmtree(upload_dir, ignore_errors=True)
            else:
                path = Path(preview["source"])
                shutil.rmtree(path, ignore_errors=True) if path.is_dir() else path.unlink(missing_ok=True)

    def discard_playlist_edit(self, token: str) -> None:
        self._playlist_plans.pop(token, None)

    def confirm(self, job_id: str, answer: bool) -> dict[str, Any]:
        job = self.jobs.get(job_id)
        gate = self._confirmations.get(job_id)
        if not job or not gate or job.get("status") != "awaiting_confirmation":
            raise KeyError(job_id)
        job["_answer"] = bool(answer)
        gate.set()
        return self.public(job)

    def get_job(self, job_id: str) -> dict[str, Any] | None:
        job = self.jobs.get(job_id)
        return self.public(job) if job else None

    @staticmethod
    def public(job: dict[str, Any]) -> dict[str, Any]:
        return {k: v for k, v in job.items() if not k.startswith("_")}


def track_id(value: str) -> str:
    if not TRACK_ID.fullmatch(value):
        raise MusicError("歌曲識別碼格式錯誤")
    return value.lower().zfill(16)


def metadata_args(track: str, fields: dict[str, Any]) -> list[str]:
    allowed = {
        "title": "title", "artist": "artist", "album": "album", "album_artist": "album-artist",
        "genre": "genre", "composer": "composer", "year": "year", "track_number": "track-number",
        "track_count": "track-count", "disc_number": "disc-number", "disc_count": "disc-count",
        "compilation": "compilation", "copyright": "copyright", "comment": "comment",
    }
    args: list[str] = ["metadata", "set"]
    for key, value in fields.items():
        if key not in allowed or value is None:
            continue
        if isinstance(value, str) and len(value) > 500:
            raise MusicError(f"欄位 {key} 超過 500 字")
        args.extend([f"--{allowed[key]}", str(value)])
    if len(args) == 2:
        raise MusicError("沒有提供要更新的標籤")
    args.append(track_id(track))
    return args


def remove_upload(path: Path) -> None:
    shutil.rmtree(path, ignore_errors=True) if path.is_dir() else path.unlink(missing_ok=True)
