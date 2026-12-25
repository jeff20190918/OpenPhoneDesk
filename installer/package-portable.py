from __future__ import annotations

import hashlib
import os
import sys
import zipfile
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 3:
        raise SystemExit("usage: package-portable.py APP_DIRECTORY OUTPUT_ZIP")

    app_dir = Path(sys.argv[1]).resolve(strict=True)
    output_zip = Path(sys.argv[2]).resolve()
    if app_dir.name != "OpenPhoneDesk" or app_dir.parent != output_zip.parent:
        raise SystemExit("app folder and portable ZIP must be siblings under dist/")
    if not app_dir.is_dir() or not (app_dir / "OpenPhoneDesk.exe").is_file():
        raise SystemExit("canonical OpenPhoneDesk folder or executable is missing")

    files = sorted(
        path
        for path in app_dir.rglob("*")
        if path.is_file() and path.relative_to(app_dir).parts[0] != "UserData"
    )
    if not files or any(path.is_symlink() for path in files):
        raise SystemExit("portable package is empty or contains a symbolic link")

    temporary_zip = output_zip.with_name(output_zip.name + ".tmp")
    try:
        with zipfile.ZipFile(
            temporary_zip,
            "w",
            compression=zipfile.ZIP_DEFLATED,
            compresslevel=6,
            allowZip64=True,
        ) as archive:
            for path in files:
                archive.write(path, path.relative_to(app_dir.parent).as_posix())

        with zipfile.ZipFile(temporary_zip, "r") as archive:
            bad_member = archive.testzip()
            if bad_member is not None:
                raise RuntimeError(f"ZIP CRC check failed at {bad_member}")

        os.replace(temporary_zip, output_zip)
    finally:
        temporary_zip.unlink(missing_ok=True)

    digest = hashlib.sha256()
    with output_zip.open("rb") as package:
        for chunk in iter(lambda: package.read(1024 * 1024), b""):
            digest.update(chunk)

    print(f"Portable ZIP: {output_zip}")
    print(f"Files: {len(files)}")
    print(f"Bytes: {output_zip.stat().st_size}")
    print(f"SHA-256: {digest.hexdigest().upper()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
