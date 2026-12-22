"""Create a separate partial backup from an edited local database."""

import hashlib
import json
import plistlib
import re
import shutil
import sqlite3
import time
import uuid
from contextlib import closing
from pathlib import Path

from .backups import BUILTIN, METADATA, BackupError, Manifest, _matcher
from .data_viewer import _payload, resolve_source, view_temp
from .i18n import _


def _archive_size(blob: bytes, data: bytes) -> bytes:
    archive = plistlib.loads(blob)
    objects = archive["$objects"]
    root = objects[archive["$top"]["root"].data]
    if not isinstance(root, dict) or "Size" not in root:
        raise BackupError(_("This backup file metadata is not supported."))
    root["Size"] = len(data)
    if "Digest" in root:
        digest = hashlib.sha1(data).digest()
        ref = root["Digest"]
        if isinstance(ref, plistlib.UID):
            obj = objects[ref.data]
            if isinstance(obj, dict) and "NS.data" in obj:
                obj["NS.data"] = digest
            elif isinstance(obj, bytes):
                objects[ref.data] = digest
            else:
                raise BackupError(_("This backup file metadata is not supported."))
        elif isinstance(ref, bytes):
            root["Digest"] = digest
        else:
            raise BackupError(_("This backup file metadata is not supported."))
    return plistlib.dumps(archive, fmt=plistlib.FMT_BINARY)


def _edit_database(path: Path, kind: str, record_id: int, edits: dict[str, str]) -> None:
    allowed = {"contacts": {"first": "First", "middle": "Middle", "last": "Last", "company": "Organization"},
               "notes": {"title": "ZTITLE", "body": "ZCONTENT"}}[kind]
    def method_id(key):
        return kind == "contacts" and re.fullmatch(r"method:[0-9]+", key)
    if not edits or any((k not in allowed and not method_id(k)) or not isinstance(v, str)
                        or len(v) > 65536 for k, v in edits.items()):
        raise BackupError(_("Invalid edit fields."))
    with closing(sqlite3.connect(path)) as db:
        if kind == "contacts":
            table, row_id = "ABPerson", record_id
            if not db.execute("SELECT 1 FROM ABPerson WHERE ROWID=?", (row_id,)).fetchone():
                raise BackupError(_("Record not found."))
        else:
            row = db.execute("SELECT ZBODY FROM ZNOTE WHERE ROWID=?", (record_id,)).fetchone()
            if not row:
                raise BackupError(_("Record not found."))
            body = db.execute("SELECT ZCONTENT FROM ZNOTEBODY WHERE ROWID=?", (row[0],)).fetchone()
            if not body or not isinstance(body[0], str) or "<" in body[0] or "<" in edits.get("body", ""):
                raise BackupError(_("This note cannot be safely edited."))
            if "title" in edits:
                db.execute("UPDATE ZNOTE SET ZTITLE=? WHERE ROWID=?", (edits["title"], record_id))
            if "body" in edits:
                db.execute("UPDATE ZNOTEBODY SET ZCONTENT=? WHERE ROWID=?", (edits["body"], row[0]))
            db.commit()
            return
        columns = {r[1] for r in db.execute(f'PRAGMA table_info("{table}")')}
        if any(allowed[k] not in columns for k in edits if k in allowed):
            raise BackupError(_("This backup database format is not supported."))
        for key, value in edits.items():
            if method_id(key):
                method = int(key.split(":")[1])
                cursor = db.execute("UPDATE ABMultiValue SET value=? WHERE ROWID=? AND record_id=? AND property IN (3,4)",
                                    (value, method, record_id))
                if cursor.rowcount != 1:
                    raise BackupError(_("Record not found."))
            else:
                db.execute(f'UPDATE "{table}" SET "{allowed[key]}"=? WHERE ROWID=?', (value, row_id))
        db.commit()


def save_edited_copy(backups, source: str, kind: str, record_id: int, edits: dict[str, str]) -> str:
    if kind not in ("contacts", "notes"):
        raise BackupError(_("This data category cannot be edited."))
    folder = resolve_source(backups, source, kind)
    snap_id = time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:6]
    target = backups.root / "Snapshots" / snap_id
    if target.exists():
        raise BackupError(_("Backup already exists."))
    try:
        with view_temp("edit-") as tmp:
            work = Path(tmp)
            manifest = Manifest(folder, work)
            try:
                if manifest.encrypted:
                    raise BackupError(_("Editing encrypted backups is not supported."))
                match = _matcher({"kind": kind})
                with closing(manifest.connect()) as db:
                    rows = db.execute("SELECT fileID, domain, relativePath, flags, file FROM Files").fetchall()
                kept = [r for r in rows if match(r[1], r[2])]
                name = "AddressBook.sqlitedb" if kind == "contacts" else "notes.sqlite"
                candidates = [r for r in kept if r[2].rsplit("/", 1)[-1] == name and r[3] == 1]
                if len(candidates) != 1:
                    raise BackupError(_("This backup database format is not supported."))
                fid, domain, rel, _, blob = candidates[0]
                if not re.fullmatch(r"[a-fA-F0-9]{40}", fid):
                    raise BackupError(_("Invalid backup file identifier."))
                base = work / name
                base.write_bytes(_payload(folder, manifest, (fid, blob)))
                side_ids = set()
                for sid, sd, sp, flags, sb in kept:
                    if sd == domain and sp in (rel + "-wal", rel + "-shm") and flags == 1:
                        if not re.fullmatch(r"[a-fA-F0-9]{40}", sid):
                            raise BackupError(_("Invalid backup file identifier."))
                        (work / (name + ("-wal" if sp.endswith("-wal") else "-shm"))).write_bytes(
                            _payload(folder, manifest, (sid, sb)))
                        side_ids.add(sid)
                _edit_database(base, kind, record_id, edits)
                standalone = work / "edited.db"
                with closing(sqlite3.connect(base)) as src, closing(sqlite3.connect(standalone)) as dst:
                    src.backup(dst)
                with closing(sqlite3.connect(standalone)) as db:
                    if db.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
                        raise BackupError(_("Unable to validate the edited database."))
                data = standalone.read_bytes()
                updated = _archive_size(blob, data)
                out = target / folder.name
                out.mkdir(parents=True)
                for meta in METADATA:
                    shutil.copy2(folder / meta, out / meta)
                keep_ids = {r[0] for r in kept} - side_ids
                with closing(manifest.connect()) as db:
                    db.execute("CREATE TEMP TABLE keep (id TEXT PRIMARY KEY)")
                    db.executemany("INSERT INTO keep VALUES (?)", [(i,) for i in keep_ids])
                    db.execute("DELETE FROM Files WHERE fileID NOT IN (SELECT id FROM keep)")
                    db.execute("UPDATE Files SET file=? WHERE fileID=?", (updated, fid))
                    db.commit()
                manifest.save(out)
                for file_id, _domain, _rel, flags, _blob in kept:
                    if flags != 1 or file_id not in keep_ids:
                        continue
                    if not re.fullmatch(r"[a-fA-F0-9]{40}", file_id):
                        raise BackupError(_("Invalid backup file identifier."))
                    dest = out / file_id[:2] / file_id
                    dest.parent.mkdir(exist_ok=True)
                    if file_id == fid:
                        dest.write_bytes(data)
                    else:
                        shutil.copy2(folder / file_id[:2] / file_id, dest)
                meta = {"id": snap_id, "kind": kind, "name": BUILTIN[kind]["name"],
                        "udid": folder.name, "date": time.time(), "encrypted": False,
                        "files": sum(r[3] == 1 and r[0] in keep_ids for r in kept),
                        "size": sum(p.stat().st_size for p in out.rglob("*") if p.is_file())}
                meta["device_name"] = plistlib.loads((folder / "Info.plist").read_bytes()).get("Device Name")
                (target / "snapshot.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
            finally:
                manifest.close()
        return snap_id
    except Exception:
        if target.exists():
            shutil.rmtree(target)
        raise
