"""Check target-specific notices and the archive contract without a PGO build."""
import json
import tarfile
import tomllib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from notices import ROOT, SERVER, browser, dependency, generate, package, server_features


class ReleaseTests(unittest.TestCase):
    def test_all_server_distributions_include_disk_with_and_without_tls(self):
        manifest = tomllib.loads((ROOT / "crates" / SERVER / "Cargo.toml").read_text())
        defaults = set(manifest["features"]["default"])
        for platform in json.loads(Path(__file__).with_name("platforms.json").read_text()):
            target = platform["target"]
            for tls in (False, True):
                with self.subTest(target=target, tls=tls):
                    flags = server_features(target, tls)
                    features = set() if "--no-default-features" in flags else defaults.copy()
                    if "--features" in flags:
                        requested = flags[flags.index("--features") + 1].split(",")
                        features.update(f.removeprefix(f"{SERVER}/") for f in requested)
                    self.assertIn("disk", features)
                    self.assertEqual("tls" in features, tls)

    def test_archives(self):
        for target in ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc",
                       "aarch64-apple-darwin", "x86_64-apple-darwin"):
            with self.subTest(target=target), TemporaryDirectory() as tmp:
                directory = Path(tmp)
                binary = directory / "test-binary"
                binary.write_bytes(b"current build")
                path = package(binary, target, directory)
                with tarfile.open(path) as archive:
                    exe = SERVER + (".exe" if "windows" in target else "")
                    self.assertCountEqual(archive.getnames(), [exe, "THIRD_PARTY_NOTICES", "LICENSE"])
                    self.assertEqual(archive.getmember(exe).mode, 0o755)
                    self.assertEqual(archive.extractfile(exe).read(), binary.read_bytes())
                    self.assertEqual(archive.extractfile("LICENSE").read(), (ROOT / "LICENSE").read_bytes())
                    text = archive.extractfile("THIRD_PARTY_NOTICES").read().decode()
                    for expected in ("CloudCannon", "iShape-Rust", "Dr Martin Porter", "lionsoul",
                                     "TongWen", "UNICODE LICENSE V3", "Redis Labs", "Barend Gehrels",
                                     "bumpalo-", "regex-automata-", "LLVM Exceptions", "nazo-diskann-inmem-", "diskann-wide-",
                                     "Copyright (c) Microsoft Corporation.", "2018 Cong Fu, Changxu Wang, Deng Cai"):
                        self.assertIn(expected, text, expected)
                    self.assertNotIn("kevy-embedded-", text)
                    for marker in ("tikv-jemalloc-sys-", "Jason Evans <jasone@canonware.com>"):
                        self.assertEqual(marker in text, target.endswith("-linux-gnu"))

    def test_static_server_notices(self):
        for arch in ("x86_64", "aarch64", "armv7", "i686"):
            target = arch + "-unknown-linux-musl" + ("eabihf" if arch == "armv7" else "")
            with self.subTest(target=target):
                notices = generate(target, tls=True)
                self.assertIn(b"musl libc", notices)
                self.assertIn(b"bumpalo-", notices)
                self.assertIn(b"aws-lc-sys-", notices)
                self.assertNotIn(b"tikv-jemalloc-sys-", notices)
                self.assertEqual(b"diskann-inmem-" in notices, arch in ("x86_64", "aarch64"))

    def test_tls_bundle_contains_only_entry_and_companion(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            entry = directory / SERVER
            entry.write_bytes(b"tcp")
            companion = SERVER + "-tls"
            (directory / companion).write_bytes(b"provider")
            archive = package(entry, "x86_64-unknown-linux-gnu", directory, tls=True, bundled=True)
            with tarfile.open(archive) as files:
                self.assertCountEqual(files.getnames(), [SERVER, companion, "THIRD_PARTY_NOTICES", "LICENSE"])
                for name, data in [(SERVER, b"tcp"), (companion, b"provider")]:
                    self.assertEqual(files.getmember(name).mode, 0o755)
                    self.assertEqual(files.extractfile(name).read(), data)

    def test_tls_provider_is_only_in_tls_notices(self):
        target = "x86_64-unknown-linux-gnu"
        default = generate(target)
        tls = generate(target, tls=True)
        for name in (b"aws-lc-sys-", b"aws-lc-rs-", b"rustls-", b"AWS Libcrypto"):
            self.assertNotIn(name, default)
            self.assertIn(name, tls)

    def test_browser_search_sources(self):
        default = browser()
        search = browser(search=True)
        for name in (b"pagefind_stem-", b"TongWen", b"Friso vocabulary", b"Barend Gehrels"):
            self.assertNotIn(name, default)
            self.assertIn(name, search)

    def test_unreviewed_and_missing_licenses(self):
        with TemporaryDirectory() as tmp:
            for license_id in (None, "MIT AND Unknown", "MIT", "Apache-2.0"):
                with self.subTest(license=license_id), self.assertRaises(ValueError):
                    dependency(dict(name="dummy", version="1", license=license_id,
                                    source="registry+https://github.com/rust-lang/crates.io-index",
                                    manifest_path=Path(tmp) / "Cargo.toml"))

    def test_diskann_requires_registry_source(self):
        rev = "a" * 40
        url = "git+https://github.com/nazozero/DiskANN"
        for source in (f"{url}?rev={rev}#{rev}", "registry+https://example.org/index"):
            with self.subTest(source=source), self.assertRaises(ValueError):
                dependency(dict(name="diskann", version="1", license="MIT", source=source,
                                manifest_path="diskann/Cargo.toml"))


if __name__ == "__main__":
    unittest.main()
