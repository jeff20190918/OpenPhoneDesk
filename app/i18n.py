"""Server messages in the user's language.

Messages are written in English in the code: `_("Not found: {name}", name=x)`. Other languages are
dictionaries from that English text to the translation (lang_pt.py), so a missing entry stays in
English. The language comes from the `lang` cookie the UI sets; a middleware puts it in a context
variable, which asyncio tasks and asyncio.to_thread inherit. Plain threads don't: start them with
`run_in_lang()` so messages they produce later are still translated.
"""

import contextvars
import json
import re
from pathlib import Path
from typing import Any, Callable

from .lang_pt import PT
from .lang_zh_tw import ZH_TW

LANGUAGES = {"pt": PT, "zh-TW": ZH_TW}
_messages = Path(__file__).with_name("locales") / "messages.json"
if _messages.exists():
    for _lang, _entries in json.loads(_messages.read_text(encoding="utf-8")).items():
        LANGUAGES[_lang] = {**LANGUAGES.get(_lang, {}), **_entries}
_device_data = Path(__file__).with_name("locales") / "device-data.json"
if _device_data.exists():
    for _lang, _entries in json.loads(_device_data.read_text(encoding="utf-8")).items():
        LANGUAGES[_lang] = {**LANGUAGES.get(_lang, {}), **_entries}
current = contextvars.ContextVar("lang", default="en")


def translate_message(text: str) -> str:
    """Translate known messages, including formatted messages from device jobs."""
    entries = LANGUAGES.get(current.get(), {})
    if text in entries:
        return entries[text]
    for source, target in entries.items():
        if "{v" not in source:
            continue
        fields = re.findall(r"\{v\d+\}", source)
        if not fields:
            continue
        pattern = re.escape(source)
        for field in fields:
            pattern = pattern.replace(re.escape(field), "(.*?)", 1)
        match = re.fullmatch(pattern, text, re.DOTALL)
        if match:
            for field, value in zip(fields, match.groups()):
                target = target.replace(field, value)
            return target
    return text


def _(text: str, **values: Any) -> str:
    s = LANGUAGES.get(current.get(), {}).get(text, text)
    return s.format(**values) if values else s


def run_in_lang(fn: Callable[..., Any]) -> Callable[..., Any]:
    """fn wrapped to run in the caller's language (for threading.Thread targets)."""
    ctx = contextvars.copy_context()
    return lambda *a, **kw: ctx.run(fn, *a, **kw)
