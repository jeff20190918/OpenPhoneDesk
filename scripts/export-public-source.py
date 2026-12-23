"""Create a source ZIP without local records or Git history."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
ROOT_FILES = {
    ".gitattributes", ".gitignore", "LICENSE", "README.md", "README.zh-TW.md",
    "README.pt-BR.md", "CONTRIBUTING.md", "SECURITY.md",
    "THIRD-PARTY-NOTICES.md", "requirements.txt",
    "desktop.py", "run.py", "Start-iPhoneManager.bat", "Iniciar.bat",
}
SOURCE_DIRS = {"app", "checks", "docs", "installer", "native-music", "scripts", ".github"}
TEXT_SUFFIXES = {
    ".py", ".rs", ".md", ".txt", ".toml", ".lock", ".json", ".plist",
    ".js", ".cjs", ".css", ".html", ".svg", ".ps1", ".bat", ".sh", ".iss",
    ".yml", ".yaml", ".sql", ".c", ".h", ".desktop", ".proto",
}
FIXTURE_HASHES = {
    "silence-alac.m4a": "e8e1bdb74828640934c26a54e5d439353d53ddbba8dd92781b940413ba1d3d71",
    "silence-aac.m4a": "03aebf3d17c740e8677e55376e099a84fcc1dd53a2aa58bc431b6a4b22f1fcac",
    "tone-aac.m4a": "4f4c1b43a5fd9e3f28cfde7dc9fcbc79220f9e167b21407e790e228186bd8397",
    "tone-flac.flac": "fa65cdba8cc40a558257324c7682cd8e5fba67967dcd37eab42867fc92ac4c33",
    "tone-wav.wav": "737998e0e9c38fc370377e77c28805593450e3f7b0f2e694f6612cfb0b0b4931",
    "tone-aiff.aif": "ec3790b12c7289ede02b4e9cb5cc495ab32922d91c750204941ce6ed936bccdf",
    "tone-mpeg2.mp3": "cd34c1d1b80e43e176651c88854a761368523c0e9020c67f1d72594e5fad317d",
    "tone-alac.m4a": "1987b1362840940921b3f3e8d822219d7308180c96f1d35e65ba9fbb99ea0eda",
    "tone-mp3-vbr.mp3": "48c75f29f519eaf02c9cf8377e81a4120c9faa28168d361021afc7d632601801",
    "grappa-fixed-vectors.plist": "737a226ebed8700efed366b01372ada2d5b99d062b3e9da7cd6ba99f67306e4e",
    "companion-candidate-paths.json": "6bb60c3b90aa333dab0b1039042b3d773df0c1b2d205ec3e647f42ef01f99b05",
}
PRIVATE_PATTERNS = (
    re.compile(rb"(?i)[a-z]:[\\\\/]+Users[\\\\/]+(?!(?:Demo|ExampleUser|Public)(?:[\\\\/]|$))[^\\\\/\s\"']+"),
    re.compile(rb"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{16}\b"),
    re.compile(rb"-----BEGIN (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----"),
    re.compile(rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}|sk-[A-Za-z0-9]{30,})"),
)
SYNTHETIC_UDIDS = (b"00008030-001A2B3C4D5E6F70", b"00008030-0000000000000001")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New ZIP file to create")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        print("輸出檔已存在，請指定新檔名。", file=sys.stderr)
        return 1
    raw = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=ROOT
    )
    selected = []
    errors = []
    for name in sorted(set(os.fsdecode(p).replace("\\", "/") for p in raw.split(b"\0") if p)):
        rel = Path(name)
        if rel.is_absolute() or ".." in rel.parts:
            errors.append(name)
            continue
        if name not in ROOT_FILES and rel.parts[0] not in SOURCE_DIRS:
            continue
        if (name.startswith("docs/screenshots/") or name.startswith("native-music/rustunes/docs/")
                or "target" in rel.parts or "bin" in rel.parts
                or (name.startswith("native-music/vendor/") and rel.name in {".cargo-ok", "Cargo.toml.orig"})):
            continue
        path = ROOT / rel
        if not path.exists():
            continue
        if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
            errors.append(name)
            continue
        suffix = rel.suffix.lower()
        fixture = rel.parent.as_posix() in {
            "native-music/rustunes/tests/fixtures",
            "native-music/rustunes/crates/music-protocol/tests/fixtures",
        } and rel.name in FIXTURE_HASHES
        if fixture:
            if hashlib.sha256(path.read_bytes()).hexdigest() != FIXTURE_HASHES[rel.name]:
                errors.append(name)
                continue
        elif suffix not in TEXT_SUFFIXES and name not in ROOT_FILES and rel.name not in {
            "LICENSE", ".gitignore", ".gitattributes", "Cargo.lock",
            "app.ico", "favicon.ico", "idevice-MIT.txt", "MPL-2.0.txt", "AppRun",
        }:
            errors.append(name)
            continue
        data = path.read_bytes()
        for value in SYNTHETIC_UDIDS:
            data = data.replace(value, b"")
        if any(pattern.search(data) for pattern in PRIVATE_PATTERNS):
            errors.append(name)
            continue
        selected.append((path, name))
    if errors:
        print("發現需人工核對的檔案，未建立公開壓縮檔。", file=sys.stderr)
        for name in errors:
            print(name, file=sys.stderr)
        return 1
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED) as archive:
        for path, name in selected:
            archive.write(path, name)
    print(f"已建立公開原始碼壓縮檔，共 {len(selected)} 個檔案。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
