"""Validate the bundled interface and server translations."""
import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LANGUAGES = {"zh-TW", "zh-CN", "en", "ja", "ko", "ru", "es", "fr", "de", "it", "pt"}
FIELDS = re.compile(r"\{\w+\}")


class LocaleTests(unittest.TestCase):
    def test_bundled_dictionaries(self):
        js = (ROOT / "app/static/lang/locales.generated.js").read_text(encoding="utf-8")
        client = json.loads(js.split("Object.assign(I18N, ", 1)[1].removesuffix(");\n"))
        server = json.loads((ROOT / "app/locales/messages.json").read_text(encoding="utf-8"))
        for dictionaries in (client, server):
            self.assertEqual(set(dictionaries), LANGUAGES)
            keys = set(dictionaries["en"])
            for language, entries in dictionaries.items():
                with self.subTest(language=language):
                    self.assertEqual(set(entries), keys)
                    for source, translation in entries.items():
                        self.assertEqual(sorted(FIELDS.findall(source)), sorted(FIELDS.findall(translation)), source)
                        self.assertNotIn("ZZZOPD", translation)
                        self.assertNotIn("▁", translation, source)

    def test_english_music_labels(self):
        js = (ROOT / "app/static/lang/locales.generated.js").read_text(encoding="utf-8")
        english = json.loads(js.split("Object.assign(I18N, ", 1)[1].removesuffix(");\n"))["en"]
        for source, label in {
            "iPhone 音樂": "iPhone Music",
            "進階選項": "Advanced options",
            "匯出音樂備份": "Export music backup",
            "新增播放清單": "Add playlist",
            "播放次數": "Play count",
        }.items():
            self.assertEqual(english[source], label)

    def test_server_messages(self):
        from app import i18n
        for language in LANGUAGES:
            token = i18n.current.set(language)
            try:
                self.assertIn("example", i18n._("Device not found: {error}", error="example"))
            finally:
                i18n.current.reset(token)


if __name__ == "__main__":
    unittest.main()
