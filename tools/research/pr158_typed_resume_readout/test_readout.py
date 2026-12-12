#!/usr/bin/env python3
"""Pure synthetic ZIP/HTTP-header controls; no network or product invocation."""
import io
import json
from pathlib import Path
import stat
import tempfile
import unittest
import warnings
import zipfile

import readout


class BytesReader:
    def __init__(self, body):
        self.body, self.ranges = body, []

    def read(self, start, size, purpose):
        self.ranges.append((start, size, purpose))
        readout.require(0 <= start < len(self.body) and size <= len(self.body) - start,
                        "synthetic out-of-bounds range")
        return self.body[start:start + size]


def archive(items, method=zipfile.ZIP_DEFLATED):
    stream = io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", UserWarning)
        with zipfile.ZipFile(stream, "w", compression=method) as output:
            for name, body in items:
                output.writestr(name, body)
    return stream.getvalue()


class ReadoutControls(unittest.TestCase):
    def setup_reader(self, body):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        frozen = json.loads((readout.HERE / "frozen.json").read_text())
        frozen["artifact"]["size_in_bytes"] = len(body)
        frozen["required"] = ["status.json"]
        receipt = dict(ranges=[], members=[])
        reader = BytesReader(body)
        directory = readout.Directory(reader, frozen, receipt, Path(temporary.name), lambda: None)
        return directory, receipt, reader

    def test_selected_original_bytes_and_unselected_payload(self):
        content = b'{"status":"HOLD_PARTIAL_OR_AA","observed_rows":{"aa":120,"ab":88}}\n'
        body = archive([
            ("typed-resume-new/status.json", content),
            ("typed-resume-new/build/commands/004-rustc-version.stdout", b"rustc test\n"),
            ("typed-resume-new/measurements/measurements/aa/summary.json", b"[]\n"),
            ("typed-resume-new/measurements/measurements/aa/runs.jsonl", b"raw\n"),
            ("typed-resume-new/build/builds/candidate/bin/server", b"\x7fELF" * 20000),
            ("typed-resume-console.log", b"not selected\n"),
        ])
        directory, receipt, _ = self.setup_reader(body)
        entries = directory.read()
        self.assertEqual(len(entries), 3)
        for entry in entries:
            directory.extract(entry)
        self.assertEqual((directory.output / "selected/typed-resume-new/status.json").read_bytes(), content)
        self.assertEqual(receipt["members"][0]["sha256"], readout.digest(content))
        self.assertFalse((directory.output / "zip-tail.bin").exists())
        self.assertEqual(len(list((directory.output / "selected").rglob("*.jsonl"))), 0)
        self.assertEqual(len(list((directory.output / "selected").rglob("server"))), 0)

    def test_paths_duplicate_and_symlink_refused(self):
        for name in ("../status.json", "/status.json", "a/../status.json", "a\\status.json"):
            directory, _, _ = self.setup_reader(archive([(name, b"{}")]))
            with self.subTest(name=name), self.assertRaises(readout.Hold):
                directory.read()
        directory, _, _ = self.setup_reader(archive([("a", b"1"), ("a", b"2")]))
        with self.assertRaises(readout.Hold):
            directory.read()
        link = zipfile.ZipInfo("typed-resume-new/status.json")
        link.create_system = 3
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        directory, _, _ = self.setup_reader(archive([(link, b"/etc/passwd")]))
        with self.assertRaises(readout.Hold):
            directory.read()

    def test_crc_and_local_name_refused(self):
        body = bytearray(archive([("typed-resume-new/status.json", b'{"status":"x"}')], zipfile.ZIP_STORED))
        directory, _, _ = self.setup_reader(bytes(body))
        entries = directory.read()
        offset = entries[0]["offset"] + 30 + len(entries[0]["raw_name"])
        body[offset] ^= 1
        directory, _, _ = self.setup_reader(bytes(body))
        entry = directory.read()[0]
        with self.assertRaises(readout.Hold):
            directory.extract(entry)
        body = bytearray(archive([("typed-resume-new/status.json", b"{}")]))
        body[30] = ord("X")
        directory, _, _ = self.setup_reader(bytes(body))
        entry = directory.read()[0]
        with self.assertRaises(readout.Hold):
            directory.extract(entry)

    def test_member_limit_and_directory_size_refused(self):
        directory, _, _ = self.setup_reader(archive([("typed-resume-new/status.json", b"x" * 50)]))
        directory.limits["member_uncompressed_bytes"] = 49
        with self.assertRaises(readout.Hold):
            directory.read()
        directory, _, _ = self.setup_reader(archive([("typed-resume-new/status.json", b"{}")]))
        directory.limits["central_directory_bytes"] = 4
        with self.assertRaises(readout.Hold):
            directory.read()

    def test_http_identity_is_fail_closed(self):
        headers = {"Content-Range": "bytes 7-10/100", "Content-Length": "4"}
        readout.Network.response_headers(206, headers, 7, 4, 100)
        for status, changed in (
            (200, headers),
            (206, dict(headers, **{"Content-Range": "bytes 7-10/101"})),
            (206, dict(headers, **{"Content-Length": "100"})),
            (206, dict(headers, **{"Content-Encoding": "gzip"})),
        ):
            with self.subTest(status=status, changed=changed), self.assertRaises(readout.Hold):
                readout.Network.response_headers(status, changed, 7, 4, 100)

    def test_zip64_local_sizes_supported(self):
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as output:
            with output.open("typed-resume-new/status.json", "w", force_zip64=True) as member:
                member.write(b'{"status":"small"}\n')
        directory, receipt, _ = self.setup_reader(stream.getvalue())
        directory.extract(directory.read()[0])
        self.assertTrue(receipt["members"][0]["crc32_verified"])

    def test_malformed_eocd_and_budget_before_request(self):
        body = archive([("typed-resume-new/status.json", b"{}")])
        directory, _, _ = self.setup_reader(body[:-1])
        with self.assertRaises(readout.Hold):
            directory.read()
        network = object.__new__(readout.Network)
        network.url, network.total = "https://unused.invalid/", 100
        network.receipt, network.checkpoint = {"ranges": []}, lambda: None
        network.limits = {"range_requests": 1, "total_range_bytes": 3, "total_network_bytes": 3}
        network.range_bytes, network.network_bytes = 0, 0
        with self.assertRaises(readout.Hold):
            network.read(0, 4, "must not open network")
        self.assertEqual(network.receipt["ranges"], [])


if __name__ == "__main__":
    unittest.main()
