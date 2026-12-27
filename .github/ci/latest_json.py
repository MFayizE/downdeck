#!/usr/bin/env python3
"""Writes `latest.json`, the list that Downdeck asks when the user clicks on "Update now".

latest_json.py <version> <released_at> <folder with one folder release-<platform> each> <output file>

Each kind of installer has its own name in the list, see `Kind::key` in
apps/desktop/src-tauri/src/self_update.rs. Those without an ending are the ones of version 0.3.0.
"""
import hashlib
import json
import pathlib
import re
import sys

RELEASES = "https://github.com/MFayizE/downdeck/releases/download"
KINDS = {
    "windows": {".exe": "", ".msi": "-msi"},
    "macos": {".dmg": ""},
    "linux": {".deb": "", ".rpm": "-rpm", ".AppImage": "-appimage"},
}


def entries(version, collected):
    platforms = {}
    for folder in sorted(collected.glob("release-*")):
        platform = folder.name.removeprefix("release-")
        for ending, name in KINDS.get(platform.split("-")[0], {}).items():
            files = [file for file in folder.iterdir() if file.name.endswith(ending)]
            if not files:
                continue
            key = platform + name
            if len(files) > 1:
                raise SystemExit(f"ERROR: more than one file for {key}: {[file.name for file in files]}")
            if not re.fullmatch(r"[A-Za-z0-9._+-]+", files[0].name):
                raise SystemExit(f"ERROR: a name that has no place in an address: {files[0].name!r}")
            data = files[0].read_bytes()
            platforms[key] = {
                "url": f"{RELEASES}/v{version}/{files[0].name}",
                "sha256": hashlib.sha256(data).hexdigest(),
                "size_bytes": len(data),
            }
    return platforms


def main():
    version, released_at, collected, output = sys.argv[1:]
    platforms = entries(version, pathlib.Path(collected))
    if not platforms:
        raise SystemExit("ERROR: no installers for latest.json")
    manifest = {
        "version": version,
        "released_at": released_at,
        "notes": f"Downdeck {version} release",
        "platforms": platforms,
    }
    text = json.dumps(manifest, indent=2) + "\n"
    pathlib.Path(output).write_text(text, encoding="utf-8", newline="\n")


main()
