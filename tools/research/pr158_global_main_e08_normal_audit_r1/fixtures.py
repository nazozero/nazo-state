#!/usr/bin/env python3
"""Small parser/archive fixtures only. No network, Cargo, ELF or product execution."""
import gzip
import hashlib
import io
import json
from pathlib import Path
import struct
import tarfile
import tempfile
import unittest
import warnings
import zipfile

from contracts import SOURCE_CONTRACTS, cargo_rows, normal_rustc_contract
from stream_archive import ELFS, MAIN_ELFS, verify_zip


def tar_bytes(extra=None, elf_names=ELFS):
    output = io.BytesIO()
    with tarfile.open(fileobj=output, mode='w', format=tarfile.PAX_FORMAT) as archive:
        for name in sorted(elf_names):
            body = b'\x7fELF' + name.encode() * 3  # inert bytes; never an executable fixture
            member = tarfile.TarInfo('parent/build/' + name)
            member.mode, member.size = 0o755, len(body)
            archive.addfile(member, io.BytesIO(body))
        body = b'{"fixture":true}\n'
        member = tarfile.TarInfo('parent/build/record.json')
        member.size = len(body)
        archive.addfile(member, io.BytesIO(body))
        if extra:
            extra(archive)
    return output.getvalue()


def zip_bytes(packed, duplicate=False):
    output = io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter('ignore', UserWarning)
        with zipfile.ZipFile(output, mode='w', compression=zipfile.ZIP_STORED) as archive:
            archive.writestr('artifact-parent.archive.json', b'{}\n')
            archive.writestr('artifact-parent/ci-execution.json', b'{}\n')
            archive.writestr('artifact-parent.tar.gz', packed)
            if duplicate:
                archive.writestr('artifact-parent.archive.json', b'{}\n')
    return output.getvalue()


class StreamContracts(unittest.TestCase):
    def check_stream(self, data, elf_names=ELFS):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            packed = root / 'input.zip'
            packed.write_bytes(data)
            report, outer = verify_zip(packed, 'parent', root / 'stream', elf_names)
            self.assertEqual(report['elf_members'], len(elf_names))
            self.assertEqual(len(report['outer']), 3)
            self.assertTrue(all(row['crc_verified'] for row in report['outer']))
            self.assertTrue(report['gzip_crc_verified'])
            materialized = list((root / 'stream').rglob('*'))
            self.assertEqual([p.name for p in materialized if p.is_file()], ['record.json'])
            self.assertEqual(set(outer), {'artifact-parent.archive.json',
                                         'artifact-parent/ci-execution.json'})
            expected = {name: hashlib.sha256(b'\x7fELF' + name.encode() * 3).hexdigest()
                        for name in elf_names}
            actual = {Path(row['path']).name: row['sha256']
                      for row in report['inner'] if row['kind'] == 'ELF'}
            self.assertEqual(actual, expected)
            return report

    def rejected(self, data, kind):
        with self.assertRaises(kind):
            self.check_stream(data)

    def test_all_six_bodies_stream_without_materialization(self):
        self.check_stream(zip_bytes(gzip.compress(tar_bytes())))

    def test_main_three_bodies_and_full_roster_mismatch(self):
        self.check_stream(zip_bytes(gzip.compress(tar_bytes(elf_names=MAIN_ELFS))), MAIN_ELFS)
        with self.assertRaises(ValueError):
            self.check_stream(zip_bytes(gzip.compress(tar_bytes())), MAIN_ELFS)
        with self.assertRaises(ValueError):
            self.check_stream(zip_bytes(gzip.compress(tar_bytes(elf_names=MAIN_ELFS))), ELFS)

    def test_zip_crc_corruption_rejected(self):
        data = bytearray(zip_bytes(gzip.compress(tar_bytes())))
        # First stored JSON body: corrupt it without changing ZIP CRC metadata.
        name_len, extra_len = struct.unpack_from('<HH', data, 26)
        data[30 + name_len + extra_len] ^= 1
        self.rejected(data, zipfile.BadZipFile)

    def test_gzip_footer_crc_corruption_rejected_with_valid_outer_zip(self):
        packed = bytearray(gzip.compress(tar_bytes()))
        packed[-8] ^= 1
        self.rejected(zip_bytes(bytes(packed)), gzip.BadGzipFile)

    def test_duplicate_zip_path_rejected(self):
        self.rejected(zip_bytes(gzip.compress(tar_bytes()), duplicate=True), ValueError)

    def test_duplicate_tar_path_rejected(self):
        def extra(archive):
            member = tarfile.TarInfo('parent/build/server')
            member.size = 4
            archive.addfile(member, io.BytesIO(b'\x7fELF'))
        self.rejected(zip_bytes(gzip.compress(tar_bytes(extra))), ValueError)

    def test_tar_traversal_and_symlink_rejected(self):
        def escape(archive):
            member = tarfile.TarInfo('../escape')
            member.size = 1
            archive.addfile(member, io.BytesIO(b'x'))
        def symlink(archive):
            member = tarfile.TarInfo('parent/build/link')
            member.type, member.linkname = tarfile.SYMTYPE, '../../escape'
            archive.addfile(member)
        for extra in (escape, symlink):
            self.rejected(zip_bytes(gzip.compress(tar_bytes(extra))), ValueError)

    def test_unknown_elf_and_nonzero_after_tar_rejected(self):
        def extra(archive):
            member = tarfile.TarInfo('parent/build/extra')
            member.size = 4
            archive.addfile(member, io.BytesIO(b'\x7fELF'))
        self.rejected(zip_bytes(gzip.compress(tar_bytes(extra))), ValueError)
        self.rejected(zip_bytes(gzip.compress(tar_bytes() + b'not-tar-padding')), ValueError)


class CompilerRecordContracts(unittest.TestCase):
    def parse_rustc(self, text, expected_features=None):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / 'normal.stderr'
            path.write_text(text)
            return normal_rustc_contract(path, expected_features or {
                'nazo_state': [], 'nazo_state_server': []})

    def test_three_fresh_normal_rustc_contract_and_negative_controls(self):
        lines = []
        for name, kind in (('nazo_state', 'lib'), ('nazo_state_server', 'lib'),
                           ('nazo_state_server', 'bin')):
            lto = 'lto=thin' if kind == 'bin' else 'linker-plugin-lto'
            lines.append('Running ' + chr(96) + 'rustc --crate-name ' + name
                         + ' src/lib.rs --crate-type ' + kind
                         + ' -C opt-level=3 -C codegen-units=1 -C debuginfo=1 -C ' + lto
                         + chr(96))
        text = '\n'.join(lines) + '\n'
        self.assertEqual(len(self.parse_rustc(text)), 3)
        for changed in (text.replace('codegen-units=1', 'codegen-units=128', 1),
                        text.replace(' -C opt-level=3', ' -C target-cpu=native -C opt-level=3', 1),
                        text.replace(' -C opt-level=3', ' -C panic=abort -C opt-level=3', 1),
                        text + lines[0] + '\n', '\n'.join(lines[:2]) + '\n'):
            with self.assertRaises(ValueError):
                self.parse_rustc(changed)

    def test_main_and_e08_exact_raw_feature_cfg_and_wrong_role_rejected(self):
        for role in SOURCE_CONTRACTS.values():
            expected = {'nazo_state': role['core_features'],
                        'nazo_state_server': role['server_features']}
            lines = []
            for name, kind in (('nazo_state', 'lib'), ('nazo_state_server', 'lib'),
                               ('nazo_state_server', 'bin')):
                lto = 'lto=thin' if kind == 'bin' else 'linker-plugin-lto'
                features = ''.join(' --cfg \'feature="' + feature + '"\''
                                   for feature in expected[name])
                lines.append('Running ' + chr(96) + 'rustc --crate-name ' + name
                             + ' src/lib.rs --crate-type ' + kind + features
                             + ' -C opt-level=3 -C codegen-units=1 -C debuginfo=1 -C ' + lto
                             + chr(96))
            text = '\n'.join(lines) + '\n'
            actual = self.parse_rustc(text, expected)
            self.assertEqual([row['features'] for row in actual],
                             [expected['nazo_state'], expected['nazo_state_server'],
                              expected['nazo_state_server']])
            changed = text.replace(' -C opt-level=3',
                                   ' --cfg \'feature="undeclared"\' -C opt-level=3', 1)
            with self.assertRaises(ValueError):
                self.parse_rustc(changed, expected)
            other = next(r for r in SOURCE_CONTRACTS.values() if r['role'] != role['role'])
            with self.assertRaises(ValueError):
                self.parse_rustc(text, {'nazo_state': other['core_features'],
                                        'nazo_state_server': other['server_features']})

    def test_cargo_forwarded_lines_preserved_and_unknown_lines_rejected(self):
        text = '[fixture 1.2.3] cargo:rerun-if-changed=src/lib.rs\n'
        text += json.dumps({'reason': 'compiler-artifact'}) + '\n'
        text += json.dumps({'reason': 'build-finished', 'success': True}) + '\n'
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / 'normal.jsonl'
            path.write_text(text)
            parsed = cargo_rows(path)
            self.assertEqual(parsed['receipt']['forwarded_lines'], 1)
            self.assertEqual(parsed['receipt']['full_stream_sha256'],
                             hashlib.sha256(text.encode()).hexdigest())
            for changed in ('unexpected stdout\n' + text,
                            text + '{"reason":"build-finished","success":true}\n',
                            text + '{"x":1,"x":2}\n'):
                path.write_text(changed)
                with self.assertRaises(ValueError):
                    cargo_rows(path)


if __name__ == '__main__':
    unittest.main()
