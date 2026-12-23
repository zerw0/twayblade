"""Tests for fetch-webrtc.py; no network."""
import hashlib
import importlib.util
import re
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("fetch_webrtc", HERE / "fetch-webrtc.py")
fetch_webrtc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fetch_webrtc)

TRIPLE = "linux-x64-release"


class FetchWebrtc(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.dest = self.root / "dest"
        pins = dict(fetch_webrtc.SHA256)
        self.addCleanup(lambda: fetch_webrtc.SHA256.update(pins))

    def archive(self, name, pin=True):
        path = self.root / "a.zip"
        with zipfile.ZipFile(path, "w") as bundle:
            bundle.writestr(name, "data")
        if pin:
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            fetch_webrtc.SHA256[TRIPLE] = digest
        return path.as_uri()

    def test_a_matching_archive_is_unpacked_and_reused(self):
        url = self.archive(f"{TRIPLE}/lib/libwebrtc.a")
        path = fetch_webrtc.fetch(TRIPLE, self.dest, url)
        self.assertEqual((path / "lib/libwebrtc.a").read_text(), "data")
        # A second run needs no download.
        self.assertEqual(fetch_webrtc.fetch(TRIPLE, self.dest, "file:///missing"), path)

    def test_a_changed_archive_is_refused_and_leaves_nothing(self):
        url = self.archive(f"{TRIPLE}/lib/libwebrtc.a", pin=False)
        with self.assertRaisesRegex(SystemExit, "does not match"):
            fetch_webrtc.fetch(TRIPLE, self.dest, url)
        self.assertEqual(list(self.dest.iterdir()), [])

    def test_paths_outside_the_folder_are_refused(self):
        url = self.archive("../outside")
        with self.assertRaisesRegex(SystemExit, "unsafe path"):
            fetch_webrtc.fetch(TRIPLE, self.dest, url)
        self.assertFalse((self.root / "outside").exists())
        self.assertEqual(list(self.dest.iterdir()), [])

    def test_the_tag_is_the_one_the_build_and_nix_use(self):
        nix = (HERE.parent / "nix/webrtc-sources.nix").read_text()
        self.assertIn(fetch_webrtc.TAG.removeprefix("webrtc-"), nix)
        for digest in fetch_webrtc.SHA256.values():
            self.assertRegex(digest, re.compile(r"^[0-9a-f]{64}$"))


if __name__ == "__main__":
    unittest.main()
