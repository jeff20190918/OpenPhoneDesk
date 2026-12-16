"""Check a portable release for local paths and private application data."""

import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def main() -> int:
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_dir():
        print("請指定發布資料夾。", file=sys.stderr)
        return 1
    release = Path(sys.argv[1])
    paths = [str(ROOT), str(Path.home())]
    paths += [path.replace(chr(92), "/") for path in paths]
    needles = [path.lower().encode(encoding) for path in paths for encoding in ("utf-8", "utf-16le")]
    errors = []
    for directory, _, files in os.walk(release):
        for name in files:
            path = Path(directory) / name
            try:
                with path.open("rb") as stream:
                    tail = b""
                    while chunk := stream.read(1024 * 1024):
                        block = (tail + chunk).lower()
                        if any(needle in block for needle in needles):
                            errors.append(path.relative_to(release))
                            break
                        tail = block[-512:]
            except OSError:
                errors.append(path.relative_to(release))
    if errors:
        print("發布資料夾含本機路徑或無法讀取的檔案。", file=sys.stderr)
        for path in errors:
            print(path, file=sys.stderr)
        return 1
    print("發布資料夾本機路徑檢查通過。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
