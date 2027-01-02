#!/usr/bin/env python3
"""Assemble an allowlisted, source-only GitHub upload bundle."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import os

root = Path(__file__).resolve().parents[1]
os.chdir(root)
files = [Path(p) for p in (
    ".github/workflows/android.yml", ".gitignore", "Cargo.toml", "Cargo.lock", "README.md",
    "android/settings.gradle.kts", "android/gradle.properties", "android/app/build.gradle.kts",
    "examples/training.json", "examples/weapons/profiles.json", "scripts/activate.py", "scripts/activate.cmd",
    "scripts/activate.command", "scripts/build.sh", "scripts/verify_apk.py", "scripts/source_zip.py",
)]
files += sorted(Path("crates").glob("*/Cargo.toml"))
files += sorted(Path("crates").rglob("*.rs"))
files += sorted(p for p in Path("android/app/src/main").rglob("*") if p.suffix in {".kt", ".aidl", ".xml"})
files += sorted(Path("android/app/src/test").rglob("*.kt"))
output = Path("FlowMap-GitHub.zip")
with ZipFile(output, "w", compression=ZIP_DEFLATED, compresslevel=9) as z:
    for path in files:
        if not path.is_file() or path.resolve() != root / path:
            raise ValueError(path)
        z.write(path, path.as_posix())
with ZipFile(output) as z:
    assert z.testzip() is None
    assert ".github/workflows/android.yml" in z.namelist()
    assert len(z.namelist()) == len(set(z.namelist()))
print(output, len(files), "files", output.stat().st_size, "bytes")
