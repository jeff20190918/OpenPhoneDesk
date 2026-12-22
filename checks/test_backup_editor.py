import hashlib
import plistlib
import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from types import SimpleNamespace

from app.backup_editor import save_edited_copy
from app.data_viewer import load_view, read_records


class BackupEditorTests(unittest.TestCase):
    def test_contact_copy_preserves_original(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            phone = root / "phone"
            phone.mkdir()
            for name in ("Info.plist", "Manifest.plist", "Status.plist"):
                (phone / name).write_bytes(plistlib.dumps({"IsEncrypted": False}))
            rel = "Library/AddressBook/AddressBook.sqlitedb"
            fid = hashlib.sha1(("HomeDomain-" + rel).encode()).hexdigest()
            payload = phone / fid[:2] / fid
            payload.parent.mkdir()
            with closing(sqlite3.connect(payload)) as db:
                db.executescript("""
                    CREATE TABLE ABPerson (First TEXT, Middle TEXT, Last TEXT, Organization TEXT);
                    CREATE TABLE ABMultiValue (record_id INTEGER, property INTEGER, value TEXT);
                    INSERT INTO ABPerson VALUES ('美', '', '王', '');
                    INSERT INTO ABMultiValue VALUES (1, 3, '123');
                """)
            original = payload.read_bytes()
            archive = {"$archiver": "NSKeyedArchiver", "$version": 100000,
                       "$top": {"root": plistlib.UID(1)}, "$objects": ["$null", {"Size": len(original)}]}
            with closing(sqlite3.connect(phone / "Manifest.db")) as db:
                db.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
                db.execute("INSERT INTO Files VALUES (?, ?, ?, 1, ?)",
                           (fid, "HomeDomain", rel, plistlib.dumps(archive, fmt=plistlib.FMT_BINARY)))
                db.commit()
            snapshots = []
            backups = SimpleNamespace(root=root, listing=lambda: {
                "full": [{"udid": "phone", "complete": True, "path": str(phone)}], "snapshots": snapshots})
            sid = save_edited_copy(backups, "full:phone", "contacts", 1, {"first": "小美", "method:1": "456"})
            self.assertEqual(payload.read_bytes(), original)
            snap = root / "Snapshots" / sid
            snapshots.append({"id": sid, "kind": "contacts", "path": str(snap), "udid": "phone"})
            result = load_view(backups, "snapshot:" + sid, "contacts", "")["records"][0]
            self.assertEqual(result["first"], "小美")
            self.assertEqual(result["phones"], ["456"])

    def test_additional_categories(self):
        with closing(sqlite3.connect(":memory:")) as db:
            db.executescript("""
                CREATE TABLE message (text TEXT, date INTEGER, handle_id INTEGER, is_from_me INTEGER);
                CREATE TABLE handle (id TEXT);
                INSERT INTO handle VALUES ('123');
                INSERT INTO message VALUES ('hello', 1, 1, 0);
                CREATE TABLE CalendarItem (summary TEXT, start_date REAL, end_date REAL, description TEXT);
                INSERT INTO CalendarItem VALUES ('會議', 1, 2, '');
                CREATE TABLE bookmarks (title TEXT, url TEXT);
                INSERT INTO bookmarks VALUES ('網站', 'https://example.com');
            """)
            self.assertEqual(read_records(db, "messages")[0]["body"], "hello")
            self.assertEqual(read_records(db, "calendar")[0]["title"], "會議")
            self.assertEqual(read_records(db, "safari")[0]["title"], "網站")
