"""Read selected records from local iPhone backups without changing the backup."""

import gzip
import re
import sqlite3
import tempfile
import zlib
from contextlib import closing
from pathlib import Path

from cryptography.hazmat.primitives import padding
from bpylist2 import archiver
from pyiosbackup.manifest_dbs.sqlite3 import MBFile  # registers the backup archive class

from .backups import BackupError, Backups, Manifest
from . import system
from .i18n import _

KINDS = {
    "messages": ("sms.db",),
    "calls": ("CallHistory.storedata",),
    "contacts": ("AddressBook.sqlitedb",),
    "notes": ("NoteStore.sqlite", "notes.sqlite"),
    "calendar": ("Calendar.sqlitedb",),
    "safari": ("Bookmarks.db",),
}
APPLE_EPOCH = 978307200


def view_temp(prefix: str):
    root = system.application_dir() / "Temp" / "backup-view"
    root.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(prefix=prefix, dir=root)


def _varint(data: bytes, pos: int):
    value = 0
    for shift in range(0, 70, 7):
        if pos >= len(data):
            break
        b = data[pos]
        pos += 1
        value |= (b & 127) << shift
        if not b & 128:
            return value, pos
    raise ValueError("Invalid protobuf")


def _field(data: bytes, wanted: int) -> bytes:
    pos = 0
    while pos < len(data):
        tag, pos = _varint(data, pos)
        wire = tag & 7
        if wire == 0:
            _, pos = _varint(data, pos)
        elif wire in (1, 5):
            pos += 8 if wire == 1 else 4
        elif wire == 2:
            size, pos = _varint(data, pos)
            end = pos + size
            if end > len(data):
                raise ValueError("Invalid protobuf length")
            if tag >> 3 == wanted:
                return data[pos:end]
            pos = end
        else:
            raise ValueError("Unsupported protobuf")
    return b""


def note_text(blob) -> str:
    if not blob:
        return ""
    try:
        if blob[:2] == b"\x1f\x8b":
            import io
            with gzip.GzipFile(fileobj=io.BytesIO(blob)) as stream:
                raw = stream.read(16 * 1024 * 1024 + 1)
            if len(raw) > 16 * 1024 * 1024:
                return ""
        else:
            raw = bytes(blob)
        return _field(_field(_field(raw, 2), 3), 2).decode("utf-8")
    except (ValueError, OSError, UnicodeError, EOFError, zlib.error):
        return ""


def _date(value):
    if not isinstance(value, (int, float)) or not value:
        return None
    if abs(value) > 100000000000:
        value /= 1000000000
    return float(value) + APPLE_EPOCH


def _rows(db, table):
    exists = db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)).fetchone()
    if not exists:
        return []
    return [dict(row) for row in db.execute(f'SELECT rowid AS _rowid, * FROM "{table}"')]


def read_records(db, kind):
    db.row_factory = sqlite3.Row
    if kind == "notes" and db.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='ZNOTE'").fetchone():
        bodies = {r["_rowid"]: r for r in _rows(db, "ZNOTEBODY")}
        return [{"id": r["_rowid"], "editable": "legacy-note" if isinstance(
                    bodies.get(r.get("ZBODY"), {}).get("ZCONTENT"), str)
                    and "<" not in bodies[r["ZBODY"]]["ZCONTENT"] else "",
                 "title": str(r.get("ZTITLE") or ""), "body": str(bodies.get(r.get("ZBODY"), {}).get("ZCONTENT") or ""),
                 "created": _date(r.get("ZCREATIONDATE")), "date": _date(r.get("ZMODIFICATIONDATE"))}
                for r in _rows(db, "ZNOTE")]
    table = {"calls": "ZCALLRECORD", "contacts": "ABPerson", "notes": "ZICCLOUDSYNCINGOBJECT",
             "messages": "message", "calendar": "CalendarItem", "safari": "bookmarks"}[kind]
    if not db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)).fetchone():
        raise BackupError(_("This backup database format is not supported."))
    if kind == "messages":
        handles = {r["_rowid"]: r.get("id") for r in _rows(db, "handle")}
        return [{"title": str(handles.get(r.get("handle_id")) or ""),
                 "body": str(r.get("text") or ""), "date": _date(r.get("date")),
                 "originated": r.get("is_from_me")} for r in _rows(db, table)]
    if kind == "calendar":
        return [{"title": str(r.get("summary") or ""), "date": _date(r.get("start_date")),
                 "end": _date(r.get("end_date")), "body": str(r.get("description") or "")}
                for r in _rows(db, table)]
    if kind == "safari":
        return [{"title": str(r.get("title") or r.get("url") or ""), "url": str(r.get("url") or "")}
                for r in _rows(db, table) if r.get("url")]
    if kind == "calls":
        rows = _rows(db, "ZCALLRECORD")
        return [{"title": str(r.get("ZNAME") or r.get("ZADDRESS") or ""),
                 "number": str(r.get("ZADDRESS") or ""), "date": _date(r.get("ZDATE")),
                 "duration": r.get("ZDURATION"), "originated": r.get("ZORIGINATED"),
                 "answered": r.get("ZANSWERED"), "service": str(r.get("ZSERVICE_PROVIDER") or "")} for r in rows]
    if kind == "contacts":
        values = {}
        for r in _rows(db, "ABMultiValue"):
            values.setdefault(r.get("record_id"), []).append(r)
        result = []
        for r in _rows(db, "ABPerson"):
            name = " ".join(str(r[k]) for k in ("First", "Middle", "Last") if r.get(k))
            phones, emails, methods = [], [], []
            for v in values.get(r["_rowid"], []):
                if v.get("property") == 3:
                    phones.append(str(v.get("value") or ""))
                elif v.get("property") == 4:
                    emails.append(str(v.get("value") or ""))
                if v.get("property") in (3, 4):
                    methods.append({"id": v["_rowid"], "kind": "phone" if v["property"] == 3 else "email",
                                    "value": str(v.get("value") or "")})
            result.append({"id": r["_rowid"], "editable": "contact",
                           "first": r.get("First") or "", "middle": r.get("Middle") or "",
                           "last": r.get("Last") or "", "title": name or str(r.get("Organization") or ""), "company": r.get("Organization"),
                           "phones": phones, "emails": emails, "methods": methods})
        return result
    rows = _rows(db, "ZICCLOUDSYNCINGOBJECT")
    data = {r["_rowid"]: r for r in _rows(db, "ZICNOTEDATA")}
    by_note = {v.get("ZNOTE") or v.get("ZNOTE1"): v for v in data.values()}
    result = []
    for r in rows:
        d = data.get(r.get("ZNOTEDATA"))
        if d is None:
            d = by_note.get(r["_rowid"])
        if d is None or r.get("ZMARKEDFORDELETION"):
            continue
        result.append({"title": r.get("ZTITLE1") or r.get("ZTITLE2") or r.get("ZTITLE") or "",
                       "body": note_text(d.get("ZDATA")), "locked": bool(r.get("ZISPASSWORDPROTECTED") or d.get("ZISPASSWORDPROTECTED")),
                       "created": _date(r.get("ZCREATIONDATE1") or r.get("ZCREATIONDATE")),
                       "date": _date(r.get("ZMODIFICATIONDATE1") or r.get("ZMODIFICATIONDATE"))})
    return result


def _payload(folder, manifest, row):
    file_id, blob = row
    if not re.fullmatch(r"[a-fA-F0-9]{40}", file_id):
        raise BackupError(_("Invalid backup file identifier."))
    path = folder / file_id[:2] / file_id
    if not path.is_file():
        raise BackupError(_("Backup file is missing: {name}", name=file_id))
    if path.stat().st_size > 256 * 1024 * 1024:
        raise BackupError(_("The selected database is too large to preview."))
    raw = path.read_bytes()
    if manifest.encrypted:
        entry = archiver.unarchive(blob)
        raw = manifest.keybag.decrypt(raw, entry.encryption_key)
        unpad = padding.PKCS7(128).unpadder()
        raw = unpad.update(raw) + unpad.finalize()
    return raw


def resolve_source(backups: Backups, source: str, kind: str):
    if kind not in KINDS:
        raise BackupError(_("Unknown data category."))
    listing = backups.listing()
    if source.startswith("full:"):
        item = next((v for v in listing["full"] if v["udid"] == source[5:] and v["complete"]), None)
        folder = Path(item["path"]) if item else None
    elif source.startswith("snapshot:"):
        item = next((v for v in listing["snapshots"] if v["id"] == source[9:] and
                     v["kind"] == {"calls": "call_history"}.get(kind, kind)), None)
        folder = Path(item["path"]) / item["udid"] if item else None
    else:
        folder = None
    if folder is None:
        raise BackupError(_("Backup not found."))
    root = backups.root.resolve()
    if not folder.resolve().is_relative_to(root):
        raise BackupError(_("Backup not found."))
    return folder


def load_view(backups: Backups, source: str, kind: str, password: str):
    folder = resolve_source(backups, source, kind)
    with view_temp("view-") as temp:
        return read_folder(folder, kind, password, Path(temp))


def read_folder(folder: Path, kind: str, password: str, work: Path):
    if kind not in KINDS:
        raise BackupError(_("Unknown data category."))
    return _read_folder(folder, kind, password, work)


def _read_folder(folder: Path, kind: str, password: str, work: Path):
    manifest = Manifest(folder, work, password)
    try:
        with closing(manifest.connect()) as conn:
            rows = conn.execute("SELECT fileID, relativePath, file FROM Files WHERE flags=1").fetchall()
        candidates = [(fid, path, blob) for fid, path, blob in rows
                      if path and path.rsplit("/", 1)[-1] in KINDS[kind]]
        if not candidates:
            return {"records": [], "missing": True}
        fid, rel, blob = sorted(candidates, key=lambda r: KINDS[kind].index(r[1].rsplit("/", 1)[-1]))[0]
        base = work / rel.rsplit("/", 1)[-1]
        base.write_bytes(_payload(folder, manifest, (fid, blob)))
        domain_rows = []
        with closing(manifest.connect()) as conn:
            domain = conn.execute("SELECT domain FROM Files WHERE fileID=?", (fid,)).fetchone()[0]
            domain_rows = conn.execute("SELECT fileID, relativePath, file FROM Files WHERE domain=? AND flags=1 "
                                       "AND relativePath IN (?, ?)", (domain, rel + "-wal", rel + "-shm")).fetchall()
        for side_id, side_path, side_blob in domain_rows:
            suffix = "-wal" if side_path.endswith("-wal") else "-shm"
            (work / (base.name + suffix)).write_bytes(_payload(folder, manifest, (side_id, side_blob)))
        with closing(sqlite3.connect(base.as_uri() + "?mode=ro", uri=True)) as db:
            records = read_records(db, kind)
        return {"records": records, "missing": False}
    finally:
        manifest.close()
