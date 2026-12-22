"""Read supported data classes directly from a paired iPhone using MobileSync."""

import asyncio
import datetime
import hashlib
import logging
import plistlib
from typing import Any

from pymobiledevice3.services.mobilesync import MobileSyncService
from pymobiledevice3.services.mobilesync import ENTITY_NAME_KEY

from .backups import BackupError
from .i18n import _

log = logging.getLogger(__name__)
CLASSES = {"contacts": "com.apple.Contacts", "calendar": "com.apple.Calendars",
           "bookmarks": "com.apple.Bookmarks", "notes": "com.apple.Notes"}
# Notes uses the legacy SyncServices schema. Newer iOS versions may refuse it.
CLASS_VERSIONS = {"notes": 106}
CONTACT_ENTITY = "com.apple.contacts.Contact"
CONTACT_FIELDS = ("first name", "middle name", "last name", "company name", "job title")
CHILD_ENTITIES = {"com.apple.contacts.Phone Number": "phone", "com.apple.contacts.Email Address": "email"}


def _json_value(value: Any):
    if isinstance(value, dict):
        return {str(k): _json_value(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_json_value(v) for v in value]
    if isinstance(value, (datetime.datetime, datetime.date)):
        return value.isoformat()
    if isinstance(value, bytes):
        return None
    if value is None or isinstance(value, (str, int, float, bool)):
        return value
    return str(value)


def _record_title(record: dict, kind: str) -> str:
    fields = {"".join(c for c in str(k).lower().split(".")[-1] if c.isalnum()): v
              for k, v in record.items() if isinstance(v, str)}
    if kind == "contacts":
        name = " ".join(str(fields[k]) for k in ("firstname", "givenname", "middlename", "lastname", "familyname") if fields.get(k))
        return name or fields.get("companyname") or fields.get("organization") or fields.get("name") or ""
    return fields.get("title") or fields.get("subject") or fields.get("summary") or fields.get("name") or fields.get("url") or ""


def _revision(group: dict) -> str:
    raw = plistlib.dumps(group, fmt=plistlib.FMT_BINARY, sort_keys=True)
    return hashlib.sha256(raw).hexdigest()


def _details(record: dict, records: dict | None = None) -> list[dict]:
    def is_reference(value):
        refs = [value] if isinstance(value, str) else value
        return bool(records and isinstance(refs, list) and refs and
                    all(isinstance(r, str) and r in records for r in refs))
    return [{"label": str(k).split(".")[-1], "value": _json_value(v)}
            for k, v in record.items() if k != ENTITY_NAME_KEY and v not in (None, "", [], {}) and not is_reference(v)]


def _named_reference(value, records):
    refs = [value] if isinstance(value, str) else value
    if isinstance(refs, list) and refs and all(isinstance(r, str) and r in records for r in refs):
        return ", ".join(_record_title(records[r], "other") or r for r in refs if isinstance(records[r], dict))
    return value


def _contact_groups(records: dict) -> dict:
    groups = {rid: {rid: record} for rid, record in records.items()
              if isinstance(record, dict) and record.get(ENTITY_NAME_KEY) == CONTACT_ENTITY}
    for rid, record in records.items():
        if not isinstance(record, dict) or record.get(ENTITY_NAME_KEY) not in CHILD_ENTITIES:
            continue
        refs = record.get("contact", [])
        if isinstance(refs, str):
            refs = [refs]
        for ref in refs if isinstance(refs, list) else []:
            if ref in groups:
                groups[ref][rid] = record
    return groups


def _present(records: dict, kind: str) -> list[dict]:
    if kind == "notes":
        result = []
        for rid, record in records.items():
            if not isinstance(record, dict) or record.get(ENTITY_NAME_KEY) != "com.apple.notes.Note":
                continue
            # Never replace rich text, attachments, or unknown content types.
            editable = None
            if (isinstance(record.get("subject"), str) and isinstance(record.get("content"), str)
                    and record.get("contentType") == "text/plain"
                    and not record.get("attachments")):
                editable = {"subject": record["subject"], "content": record["content"]}
            result.append({"id": rid, "title": _record_title(record, kind), "details": _details(record, records),
                           "subtitle": _json_value(record.get("dateModified") or ""),
                           "editable": editable, "revision": _revision(record)})
        return result
    if kind == "contacts":
        groups = _contact_groups(records)
        if groups:
            result = []
            for rid, group in groups.items():
                record = group[rid]
                editable = {key: str(record.get(key) or "") for key in CONTACT_FIELDS}
                edit_labels = {key: key for key in CONTACT_FIELDS}
                details = _details(record, records)
                for child_id, child in group.items():
                    child_kind = CHILD_ENTITIES.get(child.get(ENTITY_NAME_KEY))
                    if not child_kind:
                        continue
                    editable[child_kind + ":" + child_id] = str(child.get("value") or "")
                    edit_labels[child_kind + ":" + child_id] = {
                        "label": child_kind, "type": _json_value(child.get("type") or child.get("label"))}
                    details.append({"label": child_kind, "value": _json_value(child.get("value")),
                                    "type": _json_value(child.get("type") or child.get("label"))})
                result.append({"id": rid, "title": _record_title(record, kind), "details": details,
                               "editable": editable, "edit_labels": edit_labels,
                               "revision": _revision(group), "subtitle": str(record.get("company name") or "")})
            return result
        return []
    entities = {"calendar": {"com.apple.calendars.Event", "com.apple.calendars.Task"},
                "bookmarks": {"com.apple.bookmarks.Bookmark"}}[kind]
    result = []
    for record in records.values():
        if not isinstance(record, dict) or record.get(ENTITY_NAME_KEY) not in entities:
            continue
        shown = dict(record)
        for key in ("calendar", "folder", "parent"):
            if key in shown:
                shown[key] = _named_reference(shown[key], records)
        subtitle = shown.get("start date") if kind == "calendar" else shown.get("url") or shown.get("URL")
        result.append({"title": _record_title(record, kind), "details": _details(shown, records),
                       "subtitle": _json_value(subtitle) if subtitle else ""})
    return result


def _contact_changes(group: dict, rid: str, edits: dict[str, str]) -> dict:
    changes = {}
    for key, value in edits.items():
        if not isinstance(value, str) or len(value) > 1024:
            raise BackupError(_("Invalid contact field."))
        if key in CONTACT_FIELDS:
            target, field = rid, key
        elif ":" in key:
            kind, target = key.split(":", 1)
            child = group.get(target)
            if not child or CHILD_ENTITIES.get(child.get(ENTITY_NAME_KEY)) != kind:
                raise BackupError(_("Invalid contact field."))
            if not value.strip():
                raise BackupError(_("Invalid contact field."))
            field = "value"
        else:
            raise BackupError(_("Invalid contact field."))
        if group[target].get(field, "") != value:
            changes.setdefault(target, dict(group[target]))[field] = value
    return changes


class LiveData:
    def __init__(self, devices):
        self.devices = devices
        self.lock = asyncio.Lock()

    async def read(self, udid: str, kind: str):
        if kind not in CLASSES or kind == "notes":
            raise BackupError(_("This category has no supported live device interface."))
        if self.lock.locked():
            raise BackupError(_("A live data read is already running."))
        async with self.lock:
            entry = await self.devices.get(udid)
            try:
                async with asyncio.timeout(120):
                    async with MobileSyncService(entry.lockdown) as service:
                        if kind in CLASS_VERSIONS:
                            records = await service.get_all_records(CLASSES[kind], CLASS_VERSIONS[kind])
                        else:
                            records = await service.get_all_records(CLASSES[kind])
            except TimeoutError as exc:
                raise BackupError(_("Live data read timed out. Unlock the iPhone and try again.")) from exc
            except Exception as exc:
                log.warning("live data read failed for %s: %s", kind, type(exc).__name__)
                if kind == "notes" and "No Data Store" in str(exc):
                    raise BackupError(_("This iOS version does not provide the legacy Notes sync interface.")) from exc
                raise BackupError(_("The iPhone did not allow this live data read. Check trust and sync settings.")) from exc
        return {"records": _present(records, kind)}

    async def update_note(self, udid: str, rid: str, revision: str, edits: dict[str, str]):
        if self.lock.locked():
            raise BackupError(_("A live data read is already running."))
        if not edits or any(k not in ("subject", "content") or not isinstance(v, str)
                            or len(v) > 65536 for k, v in edits.items()):
            raise BackupError(_("Invalid note field."))
        async with self.lock:
            entry = await self.devices.get(udid)
            sent = False
            try:
                async with asyncio.timeout(120):
                    async with MobileSyncService(entry.lockdown) as service:
                        records = await service.get_all_records(CLASSES["notes"], CLASS_VERSIONS["notes"])
                record = records.get(rid)
                if not isinstance(record, dict) or _revision(record) != revision:
                    raise BackupError(_("The note changed on the iPhone. Refresh before editing."))
                shown = _present({rid: record}, "notes")
                if not shown or not shown[0]["editable"]:
                    raise BackupError(_("This note cannot be safely edited."))
                changed = dict(record)
                changed.update(edits)
                if changed == record:
                    return {"verified": True}
                async with asyncio.timeout(120):
                    async with MobileSyncService(entry.lockdown) as service:
                        sent = True
                        await service.push_changes(CLASSES["notes"], {rid: changed}, CLASS_VERSIONS["notes"])
                async with asyncio.timeout(120):
                    async with MobileSyncService(entry.lockdown) as service:
                        updated = await service.get_all_records(CLASSES["notes"], CLASS_VERSIONS["notes"])
                if not isinstance(updated.get(rid), dict) or any(updated[rid].get(k) != v for k, v in edits.items()):
                    raise BackupError(_("Note write could not be verified. Refresh and check the iPhone before retrying."))
                return {"verified": True}
            except Exception as exc:
                if sent:
                    raise BackupError(_("Note write could not be verified. Refresh and check the iPhone before retrying.")) from exc
                if isinstance(exc, BackupError):
                    raise
                raise BackupError(_("The iPhone did not allow this live data read. Check trust and sync settings.")) from exc

    async def update_contact(self, udid: str, rid: str, revision: str, edits: dict[str, str]):
        if self.lock.locked():
            raise BackupError(_("A live data read is already running."))
        async with self.lock:
            entry = await self.devices.get(udid)
            try:
                async with asyncio.timeout(120):
                    async with MobileSyncService(entry.lockdown) as service:
                        records = await service.get_all_records(CLASSES["contacts"])
                group = _contact_groups(records).get(rid)
                if not group or _revision(group) != revision:
                    raise BackupError(_("The contact changed on the iPhone. Refresh before editing."))
                changes = _contact_changes(group, rid, edits)
                if not changes:
                    return {"verified": True}
                # A failure after sending may still have changed the phone. Never resend automatically.
                sent = False
                try:
                    async with asyncio.timeout(120):
                        async with MobileSyncService(entry.lockdown) as service:
                            sent = True
                            await service.push_changes(CLASSES["contacts"], changes)
                    async with asyncio.timeout(120):
                        async with MobileSyncService(entry.lockdown) as service:
                            updated = await service.get_all_records(CLASSES["contacts"])
                    verified = all(isinstance(updated.get(k), dict) and
                                   all(updated[k].get(f) == v for f, v in record.items())
                                   for k, record in changes.items())
                    if not verified:
                        raise BackupError(_("Contact write could not be verified. Refresh and check the iPhone before retrying."))
                    return {"verified": True}
                except Exception as exc:
                    if sent:
                        raise BackupError(_("Contact write could not be verified. Refresh and check the iPhone before retrying.")) from exc
                    raise
            except BackupError:
                raise
            except Exception as exc:
                log.warning("contact update failed: %s", type(exc).__name__)
                raise BackupError(_("The iPhone did not allow this live data read. Check trust and sync settings.")) from exc
