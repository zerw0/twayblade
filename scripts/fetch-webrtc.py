#!/usr/bin/env python3
"""Download LiveKit's libwebrtc prebuilt and check it against a pinned SHA-256.

    python3 scripts/fetch-webrtc.py [--dest DIR] [--triple mac-arm64-release]

The Rust build otherwise downloads this archive itself and links it without
checking what it got. Prints `LK_CUSTOM_WEBRTC=<dir>`, which makes the build use
the checked copy instead, and adds it to $GITHUB_ENV in GitHub Actions.

When LiveKit's webrtc-sys moves to another WebRTC tag, update TAG and SHA256
here and the hashes in nix/webrtc-sources.nix together.
"""
from __future__ import annotations

import argparse
import hashlib
import os
import platform
import shutil
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

TAG = "webrtc-a545de4"
URL = "https://github.com/livekit/rust-sdks/releases/download/{tag}/webrtc-{triple}.zip"
SHA256 = {
    "mac-arm64-release": "153a1f1a268b812b4a501deda6505037f29481691efec52be817f560ff09e206",
    "mac-x64-release": "c53d7d20277f7729956854f1268c372360f08732520136b559034eedae0980a2",
    "linux-x64-release": "2ece73b9a72a2cacd73d0c62ac3a414e202f37885c3c8f49dddb43c1443ac0bd",
    "linux-arm64-release": "e87dff71422c5cb1470f6cf00ecc4ad6964e746c5039831b7206b946b5d13c5f",
    "win-x64-release": "862403fcb248c7d8803487e4c22b8821c6130e89100cb9c69be95ef45ff46146",
    "win-arm64-release": "1666ced8f6b66f95c32acb33ab7f4775f3d2222412415defae91e2634fe67624",
}
# The largest archive is well under this; a runaway download stops here.
MAX_BYTES = 2 * 1024**3


def host_triple() -> str:
    system = {"Darwin": "mac", "Linux": "linux", "Windows": "win"}.get(platform.system())
    machine = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x64", "amd64": "x64"}.get(
        platform.machine().lower()
    )
    if not system or not machine:
        raise SystemExit(f"No libwebrtc prebuilt for {platform.system()} {platform.machine()}.")
    return f"{system}-{machine}-release"


def download(url: str, target: Path) -> str:
    """Save `url` to `target` and return its SHA-256."""
    digest = hashlib.sha256()
    size = 0
    with urllib.request.urlopen(url, timeout=60) as response, target.open("wb") as file:
        while chunk := response.read(1024 * 1024):
            size += len(chunk)
            if size > MAX_BYTES:
                raise SystemExit("The libwebrtc archive is larger than expected.")
            digest.update(chunk)
            file.write(chunk)
    return digest.hexdigest()


def extract(archive: Path, into: Path) -> None:
    """Unpack `archive`, refusing any entry that would land outside `into`."""
    root = into.resolve()
    with zipfile.ZipFile(archive) as bundle:
        for name in bundle.namelist():
            if not (root / name).resolve().is_relative_to(root):
                raise SystemExit("The libwebrtc archive holds an unsafe path.")
        bundle.extractall(root)


def fetch(triple: str, dest: Path, url: str | None = None) -> Path:
    """The directory of the checked prebuilt, downloading it when needed."""
    expected = SHA256.get(triple)
    if expected is None:
        raise SystemExit(f"No pinned SHA-256 for {triple}.")
    # Named by hash, so a new pin never reuses an old copy.
    final = dest / f"{TAG}-{expected[:16]}"
    if (final / triple).is_dir():
        return final / triple
    dest.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix=".webrtc-", dir=dest))
    try:
        archive = stage / "webrtc.zip"
        actual = download(url or URL.format(tag=TAG, triple=triple), archive)
        if actual != expected:
            raise SystemExit(
                f"libwebrtc for {triple} does not match its pinned SHA-256.\n"
                f"  expected {expected}\n  got      {actual}"
            )
        unpacked = stage / "unpacked"
        unpacked.mkdir()
        extract(archive, unpacked)
        if not (unpacked / triple).is_dir():
            raise SystemExit("The libwebrtc archive has an unexpected layout.")
        # Renamed only when complete, so an interrupted run is never reused.
        unpacked.rename(final)
    finally:
        shutil.rmtree(stage, ignore_errors=True)
    return final / triple


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dest", type=Path, default=Path("target/webrtc"))
    parser.add_argument("--triple", default=None, choices=sorted(SHA256))
    args = parser.parse_args()
    path = fetch(args.triple or host_triple(), args.dest).resolve()
    line = f"LK_CUSTOM_WEBRTC={path}"
    if env := os.environ.get("GITHUB_ENV"):
        with open(env, "a", encoding="utf-8") as file:
            file.write(line + "\n")
    print(line)


if __name__ == "__main__":
    sys.exit(main())
