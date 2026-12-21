"""The desktop page must navigate directly so Qt can open the release link."""
from html.parser import HTMLParser
from pathlib import Path
import unittest


class ReleaseLinkTest(unittest.TestCase):
    def test_release_link_uses_current_page(self):
        class Links(HTMLParser):
            def __init__(self):
                super().__init__()
                self.links = []

            def handle_starttag(self, tag, attrs):
                attrs = dict(attrs)
                if tag == "a" and attrs.get("id") == "versions-release":
                    self.links.append(attrs)

        parser = Links()
        parser.feed((Path(__file__).resolve().parents[1] / "app/static/index.html").read_text(encoding="utf-8"))
        self.assertEqual(len(parser.links), 1)
        self.assertEqual(parser.links[0]["href"], "https://github.com/jeff20190918/OpenPhoneDesk/releases")
        self.assertIn(parser.links[0].get("target", "_self"), ("", "_self"))


if __name__ == "__main__":
    unittest.main()
