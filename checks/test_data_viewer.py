import gzip
import plistlib
import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from types import SimpleNamespace

from app.backups import BackupError
from app.data_viewer import APPLE_EPOCH, load_view, note_text, read_records


def field(n, value):
    return bytes([n * 8 + 2, len(value)]) + value


class DataViewerTests(unittest.TestCase):
    def test_notes_protobuf(self):
        blob = gzip.compress(field(2, field(3, field(2, "備忘內容".encode()))))
        self.assertEqual(note_text(blob), "備忘內容")
        self.assertEqual(note_text(b"bad"), "")

    def test_contacts_and_calls(self):
        with sqlite3.connect(":memory:") as db:
            db.executescript("""
                CREATE TABLE ABPerson (First TEXT, Last TEXT, Organization TEXT);
                CREATE TABLE ABMultiValue (record_id INTEGER, property INTEGER, value TEXT);
                INSERT INTO ABPerson VALUES ('明', '林', '公司');
                INSERT INTO ABMultiValue VALUES (1, 3, '123'), (1, 4, 'a@b');
                CREATE TABLE ZCALLRECORD (ZADDRESS TEXT, ZDATE REAL, ZDURATION REAL, ZORIGINATED INTEGER);
                INSERT INTO ZCALLRECORD VALUES ('123', 10, 12, 1);
            """)
            contact = read_records(db, "contacts")[0]
            self.assertEqual(contact["phones"], ["123"])
            self.assertEqual(contact["emails"], ["a@b"])
            call = read_records(db, "calls")[0]
            self.assertEqual(call["date"], APPLE_EPOCH + 10)
            self.assertEqual(call["duration"], 12)

    def test_notes_join(self):
        with sqlite3.connect(":memory:") as db:
            db.executescript("""
                CREATE TABLE ZICCLOUDSYNCINGOBJECT (ZTITLE1 TEXT, ZNOTEDATA INTEGER);
                CREATE TABLE ZICNOTEDATA (ZDATA BLOB);
                INSERT INTO ZICCLOUDSYNCINGOBJECT VALUES ('標題', 1);
            """)
            db.execute("INSERT INTO ZICNOTEDATA VALUES (?)", (gzip.compress(field(2, field(3, field(2, b"body")))),))
            self.assertEqual(read_records(db, "notes")[0]["body"], "body")

    def test_unknown_source_is_rejected(self):
        backups = SimpleNamespace(listing=lambda: {"full": [], "snapshots": []}, root=Path("."))
        with self.assertRaises(BackupError):
            load_view(backups, "full:../../private", "contacts", "")

    def test_reads_local_backup_without_changing_it(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            folder = root / "phone"
            folder.mkdir()
            (folder / "Manifest.plist").write_bytes(plistlib.dumps({"IsEncrypted": False}))
            fid = "a" * 40
            (folder / "aa").mkdir()
            payload = folder / "aa" / fid
            with closing(sqlite3.connect(payload)) as db:
                db.executescript("CREATE TABLE ABPerson (First TEXT, Last TEXT); INSERT INTO ABPerson VALUES ('美', '王');")
                db.commit()
            with closing(sqlite3.connect(folder / "Manifest.db")) as db:
                db.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
                db.execute("INSERT INTO Files VALUES (?, 'HomeDomain', 'Library/AddressBook/AddressBook.sqlitedb', 1, NULL)", (fid,))
                db.commit()
            before = payload.read_bytes()
            backups = SimpleNamespace(root=root, listing=lambda: {
                "full": [{"udid": "phone", "complete": True, "path": str(folder)}], "snapshots": []})
            result = load_view(backups, "full:phone", "contacts", "")
            self.assertEqual(result["records"][0]["title"], "美 王")
            self.assertEqual(payload.read_bytes(), before)
