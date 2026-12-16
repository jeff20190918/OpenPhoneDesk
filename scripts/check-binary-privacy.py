"""Reject binaries containing local Windows user or workspace paths."""

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def main() -> int:
    if len(sys.argv) < 2:
        print("請指定要檢查的執行檔。", file=sys.stderr)
        return 1
    failed = False
    for argument in sys.argv[1:]:
        path = Path(argument)
        data = path.read_bytes()
        for encoding in ("ascii", "utf-16le"):
            def encoded(value: str) -> bytes:
                return value.lower().encode(encoding, errors="ignore")

            lowered = data.lower()
            needles = [str(ROOT), str(ROOT).replace("\\", "/"), str(Path.home())]
            needles += [chr(92) + "Users" + chr(92), "/Users/"]
            if any(encoded(value) in lowered for value in needles):
                print(f"執行檔含本機路徑，請重新編譯後再發布：{path.name}", file=sys.stderr)
                failed = True
                break
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
