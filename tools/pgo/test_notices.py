"""Check target-specific notices and the archive contract without a PGO build."""
import subprocess
import sys
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from notices import ROOT, SERVER, dependency, generate, package


class ReleaseTests(unittest.TestCase):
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
                                     "regex-automata-", "LLVM Exceptions"):
                        self.assertIn(expected, text, expected)
                    self.assertNotIn("kevy-embedded-", text)

    @unittest.skipUnless(sys.platform == "linux", "native Linux release entry")
    def test_tls_bundle_routes_once_and_fails_closed(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            entry = directory / SERVER
            subprocess.run(["rustc", "--edition=2024", "-Dwarnings",
                            ROOT / "tools/pgo/launch.rs", "-o", entry], check=True)
            for image in ("plain", "tls"):
                path = directory / image / SERVER
                path.parent.mkdir()
                path.write_text(f'#!/bin/sh\necho {image} "$@"\n')
                path.chmod(0o755)
            archive = package(entry, "x86_64-unknown-linux-gnu", directory, tls=True, bundled=True)
            with tarfile.open(archive) as files:
                for name in (SERVER, f"tls/{SERVER}", f"plain/{SERVER}"):
                    self.assertEqual(files.getmember(name).mode, 0o755)
            for args, expected in [([], "plain"), (["--config", "a b"], "tls"),
                                   (["--tls-key-file", "key"], "tls")]:
                reply = subprocess.check_output([entry, *args], text=True)
                self.assertEqual(reply.strip(), " ".join([expected, *args]))
            (directory / "tls" / SERVER).unlink()
            refused = subprocess.run([entry, "--tls-key-file", "key"], capture_output=True)
            self.assertNotEqual(refused.returncode, 0)
            self.assertEqual(refused.stdout, b"")

    def test_tls_provider_is_only_in_tls_notices(self):
        target = "x86_64-unknown-linux-gnu"
        default = generate(target)
        tls = generate(target, tls=True)
        for name in (b"aws-lc-sys-", b"aws-lc-rs-", b"rustls-", b"AWS Libcrypto"):
            self.assertNotIn(name, default)
            self.assertIn(name, tls)

    def test_unreviewed_and_missing_licenses(self):
        with TemporaryDirectory() as tmp:
            for license_id in (None, "MIT AND Unknown", "MIT", "Apache-2.0"):
                with self.subTest(license=license_id), self.assertRaises(ValueError):
                    dependency(dict(name="dummy", version="1", license=license_id,
                                    source="registry+https://github.com/rust-lang/crates.io-index",
                                    manifest_path=Path(tmp) / "Cargo.toml"))


if __name__ == "__main__":
    unittest.main()
