import unittest
from copy import deepcopy
from datetime import datetime, timezone
from types import SimpleNamespace
from unittest.mock import AsyncMock, MagicMock, patch

from app.backups import BackupError
from app.live_data import (CONTACT_ENTITY, ENTITY_NAME_KEY, LiveData, _contact_changes,
                           _contact_groups, _json_value, _present, _record_title, _revision)


def contacts():
    return {
        "c1": {ENTITY_NAME_KEY: CONTACT_ENTITY, "first name": "明", "last name": "林", "job title": "工程師"},
        "p1": {ENTITY_NAME_KEY: "com.apple.contacts.Phone Number", "contact": ["c1"], "value": "123", "type": "mobile"},
        "e1": {ENTITY_NAME_KEY: "com.apple.contacts.Email Address", "contact": ["c1"], "value": "a@b"},
    }


class LiveDataTests(unittest.IsolatedAsyncioTestCase):
    def test_contact_details_and_preserved_fields(self):
        raw = contacts()
        shown = _present(raw, "contacts")
        self.assertEqual(len(shown), 1)
        self.assertEqual(shown[0]["editable"]["phone:p1"], "123")
        group = _contact_groups(raw)["c1"]
        changes = _contact_changes(group, "c1", {"first name": "小明", "phone:p1": "456"})
        self.assertEqual(changes["c1"]["job title"], "工程師")
        self.assertEqual(changes["p1"]["contact"], ["c1"])
        self.assertEqual(raw["p1"]["value"], "123")
        with self.assertRaises(BackupError):
            _contact_changes(group, "c1", {"phone:e1": "bad"})

    async def test_write_rechecks_and_verifies(self):
        raw = contacts()
        service = MagicMock()
        service.get_all_records = AsyncMock(side_effect=lambda _: deepcopy(raw))

        async def push(_, changes):
            raw.update(deepcopy(changes))

        service.push_changes = AsyncMock(side_effect=push)
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        revision = _revision(_contact_groups(raw)["c1"])
        with patch("app.live_data.MobileSyncService", return_value=context):
            self.assertEqual(await LiveData(devices).update_contact("phone", "c1", revision, {"phone:p1": "456"}),
                             {"verified": True})
        self.assertEqual(raw["p1"]["value"], "456")
        service.push_changes.assert_awaited_once()

    async def test_stale_contact_is_never_written(self):
        raw = contacts()
        service = MagicMock()
        service.get_all_records = AsyncMock(return_value=raw)
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        with patch("app.live_data.MobileSyncService", return_value=context):
            with self.assertRaisesRegex(BackupError, "changed"):
                await LiveData(devices).update_contact("phone", "c1", "stale", {"first name": "新"})
        service.push_changes.assert_not_called()

    def test_calendar_and_bookmarks_filter_auxiliary_entities(self):
        raw = {"e": {ENTITY_NAME_KEY: "com.apple.calendars.Event", "title": "會議", "calendar": ["c"]},
               "c": {ENTITY_NAME_KEY: "com.apple.calendars.Calendar", "title": "工作"},
               "b": {ENTITY_NAME_KEY: "com.apple.bookmarks.Bookmark", "name": "網站", "url": "https://example.org"},
               "f": {ENTITY_NAME_KEY: "com.apple.bookmarks.Folder", "name": "資料夾"}}
        events = _present(raw, "calendar")
        self.assertEqual(len(events), 1)
        self.assertIn({"label": "calendar", "value": "工作"}, events[0]["details"])
        self.assertEqual(_present(raw, "bookmarks")[0]["title"], "網站")

    async def test_reads_supported_class_from_device(self):
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        service = MagicMock()
        service.get_all_records = AsyncMock(return_value={
            "id": {ENTITY_NAME_KEY: CONTACT_ENTITY, "first name": "明", "last name": "林"}})
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        with patch("app.live_data.MobileSyncService", return_value=context):
            result = await LiveData(devices).read("phone", "contacts")
        service.get_all_records.assert_awaited_once_with("com.apple.Contacts")
        self.assertEqual(result["records"][0]["title"], "明 林")
        service.push_changes.assert_not_called()

    async def test_unsupported_categories_never_connect(self):
        devices = SimpleNamespace(get=AsyncMock())
        for kind in ("messages", "calls"):
            with self.assertRaises(BackupError):
                await LiveData(devices).read("phone", kind)
        devices.get.assert_not_awaited()

    async def test_notes_read_uses_legacy_version(self):
        raw = {"n": {ENTITY_NAME_KEY: "com.apple.notes.Note", "subject": "標題",
                     "content": "內文", "contentType": "text/plain"}}
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        service = MagicMock()
        service.get_all_records = AsyncMock(return_value=raw)
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        with patch("app.live_data.MobileSyncService", return_value=context):
            result = await LiveData(devices).read("phone", "notes")
        service.get_all_records.assert_awaited_once_with("com.apple.Notes", 106)
        self.assertEqual(result["records"][0]["editable"]["content"], "內文")
        service.push_changes.assert_not_called()

    async def test_note_write_checks_revision_and_preserves_fields(self):
        raw = {"n": {ENTITY_NAME_KEY: "com.apple.notes.Note", "subject": "標題",
                     "content": "舊內文", "contentType": "text/plain", "extra": "保留"}}
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        service = MagicMock()
        service.get_all_records = AsyncMock(side_effect=lambda *_: deepcopy(raw))
        async def push(_, changes, version):
            self.assertEqual(version, 106)
            raw.update(deepcopy(changes))
        service.push_changes = AsyncMock(side_effect=push)
        context = MagicMock()
        context.__aenter__ = AsyncMock(return_value=service)
        context.__aexit__ = AsyncMock(return_value=False)
        with patch("app.live_data.MobileSyncService", return_value=context):
            live = LiveData(devices)
            with self.assertRaises(BackupError):
                await live.update_note("phone", "n", "stale", {"content": "新內文"})
            service.push_changes.assert_not_called()
            result = await live.update_note("phone", "n", _revision(raw["n"]), {"content": "新內文"})
        self.assertTrue(result["verified"])
        self.assertEqual(raw["n"]["extra"], "保留")

    def test_rich_notes_are_not_editable(self):
        raw = {"n": {ENTITY_NAME_KEY: "com.apple.notes.Note", "subject": "標題",
                     "content": "<b>文字</b>", "contentType": "text/html"}}
        self.assertIsNone(_present(raw, "notes")[0]["editable"])

    async def test_refusal_is_reported(self):
        devices = SimpleNamespace(get=AsyncMock(return_value=SimpleNamespace(lockdown=object())))
        context = MagicMock()
        context.__aenter__ = AsyncMock(side_effect=RuntimeError("refused"))
        context.__aexit__ = AsyncMock(return_value=False)
        with patch("app.live_data.MobileSyncService", return_value=context):
            with self.assertRaisesRegex(BackupError, "did not allow"):
                await LiveData(devices).read("phone", "calendar")

    def test_values_and_titles(self):
        self.assertEqual(_record_title({"summary": "會議"}, "calendar"), "會議")
        self.assertEqual(_record_title({"url": "https://example.org"}, "bookmarks"), "https://example.org")
        self.assertEqual(_json_value({"date": datetime(2024, 1, 1, tzinfo=timezone.utc), "image": b"x"}),
                         {"date": "2024-01-01T00:00:00+00:00", "image": None})
