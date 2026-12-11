import contextlib
import copy
import hashlib
import io
import json
from pathlib import Path
import stat
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import urllib.error
import warnings
import zipfile

import fetch_demand_reuse_artifact as f


def frozen_case(body=b'synthetic archive'):
    return {'schema': 'pr158.demand-reuse-audit-source-case.v1', 'frozen': True,
        'repository': f.REPOSITORY, 'run_id': f.SOURCE_RUN, 'head_sha': f.SOURCE_HEAD,
        'head_branch': f.SOURCE_BRANCH, 'artifact_name': f.ARTIFACT_NAME,
        'artifact_id': 123456789, 'archive_bytes': len(body), 'archive_sha256': hashlib.sha256(body).hexdigest(),
        'source_conclusion': 'success', 'run_attempt': 1, 'download_limits': dict(f.LIMITS)}


def metadata(case):
    return ({'id': case['run_id'], 'head_sha': case['head_sha'], 'head_branch': case['head_branch'],
             'status': 'completed', 'conclusion': case['source_conclusion'], 'run_attempt': case['run_attempt'],
             'repository': {'full_name': case['repository']}},
            {'id': case['artifact_id'], 'name': case['artifact_name'], 'size_in_bytes': case['archive_bytes'],
             'digest': 'sha256:' + case['archive_sha256'], 'expired': False,
             'workflow_run': {'id': case['run_id'], 'head_sha': case['head_sha']}})


def archive(entries):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, 'w', compression=zipfile.ZIP_STORED) as output:
        with warnings.catch_warnings():
            warnings.simplefilter('ignore', UserWarning)
            for name, body in entries:
                output.writestr(name, body)
    return buffer.getvalue()


def plenty_space():
    return SimpleNamespace(total=100 * f.MAX_EXPANDED, used=f.MAX_EXPANDED, free=99 * f.MAX_EXPANDED)


class FrozenInputControls(unittest.TestCase):
    def test_actual_completed_fixture_is_accepted(self):
        case = frozen_case()
        self.assertIs(f.validate_case(case), case)
        f.validate_metadata(case, *metadata(case))

    def test_unfrozen_case_fails_before_opener_or_token(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); case = frozen_case(); case['frozen'] = False
            path = root / 'case.json'; path.write_text(json.dumps(case))
            with mock.patch.object(f.urllib.request, 'build_opener') as opener, mock.patch.dict(f.os.environ, {}, clear=True), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(f.fetch(path, root / 'download'), 1)
            opener.assert_not_called()
            receipt = json.loads((root / 'download/provenance.json').read_text())
            self.assertFalse(receipt['member_index_complete'])
            self.assertEqual(receipt['archive_download_attempts'], 0)

    def test_identity_and_unknown_or_boolean_inputs_are_rejected(self):
        for name, value in [('repository', 'other/repository'), ('run_id', 7), ('head_sha', '0'*40),
                ('head_branch', 'other'), ('artifact_name', 'other'), ('artifact_id', True), ('archive_bytes', 0),
                ('archive_sha256', 'UNFROZEN'), ('archive_sha256', '0'*64), ('source_conclusion', 'in_progress'), ('run_attempt', True)]:
            with self.subTest(name=name, value=value):
                case = frozen_case(); case[name] = value
                with self.assertRaises(ValueError): f.validate_case(case)

    def test_old_capacity_limits_cannot_be_reused(self):
        case = frozen_case(); case['download_limits']['maximum_expanded_bytes'] = 2 * 1024**3
        with self.assertRaises(ValueError): f.validate_case(case)
        case = frozen_case(); case['download_limits']['maximum_members'] = 20000
        with self.assertRaises(ValueError): f.validate_case(case)

    def test_api_identity_conclusion_and_artifact_drift_are_rejected(self):
        case = frozen_case()
        for which, key, value in [('run', 'head_sha', 'f'*40), ('run', 'status', 'in_progress'),
                ('run', 'conclusion', 'failure'), ('run', 'run_attempt', 2), ('artifact', 'expired', True),
                ('artifact', 'digest', 'sha256:'+'0'*64), ('artifact', 'size_in_bytes', 999), ('artifact', 'name', 'other')]:
            with self.subTest(which=which, key=key):
                run, item = metadata(case); (run if which == 'run' else item)[key] = value
                with self.assertRaises(ValueError): f.validate_metadata(case, run, item)

    def test_storage_request_has_no_api_credential(self):
        request = f.storage_request('https://storage.example.invalid/artifact?signature=synthetic')
        self.assertIsNone(request.get_header('Authorization'))
        self.assertEqual(set(key.lower() for key in request.headers), {'user-agent'})

    def test_storage_redirect_cannot_be_plaintext_or_embed_credentials(self):
        for address in ['http://storage.example.invalid/x', 'https://user:secret@example.invalid/x', 'file:///tmp/x', '//storage/x']:
            with self.subTest(address=address), self.assertRaises(ValueError): f.storage_request(address)


class ArchiveControls(unittest.TestCase):
    def test_full_regular_inventory_includes_both_roots_and_directories(self):
        body = archive([('demand-reuse-evidence/', b''), ('demand-reuse-evidence/manifest.json', b'{}\n'),
                        ('demand-reuse-preflight/controls.log', b'raw log')])
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); zipped = root / 'source.zip'; zipped.write_bytes(body)
            with mock.patch.object(f.shutil, 'disk_usage', return_value=plenty_space()):
                result = f.extract_and_inventory(zipped, root / 'unpacked', root / 'archive-members.jsonl')
            rows = [json.loads(line) for line in (root / 'archive-members.jsonl').read_text().splitlines()]
            self.assertEqual((result['archive_members'], result['archive_regular_members'], result['archive_directory_members']), (3, 2, 1))
            self.assertEqual(result['expanded_bytes'], 10)
            for row in rows: self.assertEqual(f.file_identity(root / 'unpacked' / row['path']), {key: row[key] for key in ('bytes', 'sha256')})
            self.assertTrue(result['member_index_complete'])

    def test_path_escape_and_noncanonical_names_are_rejected(self):
        for name in ['../escape', '/absolute', 'a/../../escape', 'a//b', './a', 'a/./b', 'a\\b', 'C:/drive', '.', '/']:
            with self.subTest(name=name), self.assertRaises(ValueError): f.safe_member(zipfile.ZipInfo(name))

    def test_null_truncation_is_rejected(self):
        with self.assertRaises(ValueError): f.safe_member(zipfile.ZipInfo('a\x00truncated'))

    def test_symlinks_devices_and_encryption_are_rejected(self):
        for kind in [stat.S_IFLNK, stat.S_IFCHR, stat.S_IFBLK, stat.S_IFIFO, stat.S_IFSOCK]:
            item = zipfile.ZipInfo('not-regular'); item.external_attr = (kind | 0o600) << 16
            with self.subTest(kind=kind), self.assertRaises(ValueError): f.safe_member(item)
        item = zipfile.ZipInfo('encrypted'); item.flag_bits = 1
        with self.assertRaises(ValueError): f.safe_member(item)

    def test_duplicate_alias_and_file_parent_are_rejected(self):
        for entries in [[('x', b'a'), ('x', b'b')], [('x/', b''), ('x', b'a')], [('x', b'a'), ('x/child', b'b')]]:
            with zipfile.ZipFile(io.BytesIO(archive(entries))) as source:
                with self.assertRaises(ValueError): f.inspect_members(source)

    def test_member_and_expanded_limits_are_preflighted_without_allocating_bodies(self):
        item = zipfile.ZipInfo('large'); item.file_size = f.MAX_EXPANDED + 1
        source = SimpleNamespace(infolist=lambda: [item])
        with self.assertRaises(ValueError): f.inspect_members(source)
        source = SimpleNamespace(infolist=lambda: [zipfile.ZipInfo('x')] * (f.MAX_MEMBERS + 1))
        with self.assertRaises(ValueError): f.inspect_members(source)

    def test_new_bounds_accept_more_than_old_2gib_and_20000(self):
        item = zipfile.ZipInfo('large'); item.file_size = 2 * 1024**3 + 1
        source = SimpleNamespace(infolist=lambda: [item])
        self.assertEqual(f.inspect_members(source)[1]['expanded_bytes'], item.file_size)
        entries = [zipfile.ZipInfo('file-' + str(i)) for i in range(20001)]
        self.assertEqual(f.inspect_members(SimpleNamespace(infolist=lambda: entries))[1]['archive_members'], 20001)

    def test_disk_gate_is_expanded_plus_one_gib_before_any_extraction(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); zipped = root / 'source.zip'; zipped.write_bytes(archive([('x', b'abc')]))
            disk = SimpleNamespace(total=10**10, used=0, free=f.FREE_MARGIN+2)
            with mock.patch.object(f.shutil, 'disk_usage', return_value=disk), self.assertRaises(ValueError):
                f.extract_and_inventory(zipped, root / 'unpacked', root / 'archive-members.jsonl')
            self.assertFalse((root / 'unpacked').exists()); self.assertFalse((root / 'archive-members.jsonl').exists())

    def test_existing_output_or_index_cannot_be_overwritten(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); (root / 'unpacked').mkdir()
            with self.assertRaises(ValueError): f.extract_and_inventory(root / 'absent.zip', root / 'unpacked', root / 'index')
            (root / 'index').write_text('prior evidence')
            with self.assertRaises(ValueError): f.extract_and_inventory(root / 'absent.zip', root / 'new', root / 'index')

    def test_full_archive_length_and_sha_are_both_required(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); case = frozen_case(b'abcdef')
            for index, value in enumerate([b'abcde', b'abcdefg', b'abcdeg']):
                with self.subTest(value=value), self.assertRaises(ValueError): f.copy_archive(io.BytesIO(value), root / str(index), case)
            self.assertEqual(f.copy_archive(io.BytesIO(b'abcdef'), root / 'valid', case)['archive_sha256'], case['archive_sha256'])


class SingleDownloadControls(unittest.TestCase):
    def execute(self, root, body, run_mutator=None):
        case = frozen_case(body); run, item = metadata(case)
        if run_mutator is not None: run_mutator(run, item)
        case_path = root / 'case.json'; case_path.write_text(json.dumps(case, indent=2) + '\n')
        redirect = urllib.error.HTTPError('https://api.github.com/fixed', 302, 'Found', {'Location': 'https://storage.example.invalid/fixed'}, None)
        opener = mock.Mock(); opener.open.side_effect = [io.BytesIO(json.dumps(run).encode()), io.BytesIO(json.dumps(item).encode()), redirect]
        with mock.patch.object(f.urllib.request, 'build_opener', return_value=opener), \
             mock.patch.object(f.urllib.request, 'urlopen', return_value=io.BytesIO(body)) as storage, \
             mock.patch.object(f.shutil, 'disk_usage', return_value=plenty_space()), \
             mock.patch.dict(f.os.environ, {'GH_TOKEN': 'synthetic-control-token'}), contextlib.redirect_stdout(io.StringIO()):
            code = f.fetch(case_path, root / 'download')
        receipt = json.loads((root / 'download/provenance.json').read_text())
        return code, receipt, opener, storage, case_path

    def test_full_fetch_preserves_raw_inputs_and_downloads_one_body(self):
        body = archive([('demand-reuse-evidence/x', b'bytes')])
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); code, receipt, opener, storage, case_path = self.execute(root, body)
            self.assertEqual(code, 0); self.assertEqual(receipt['status'], 'verified')
            self.assertEqual(receipt['archive_download_attempts'], 1); self.assertEqual(opener.open.call_count, 3)
            storage.assert_called_once()
            self.assertIsNone(storage.call_args.args[0].get_header('Authorization'))
            for call in opener.open.call_args_list: self.assertEqual(call.args[0].get_header('Authorization'), 'Bearer synthetic-control-token')
            self.assertEqual(case_path.read_bytes(), (root / 'download/source-case.json').read_bytes())
            self.assertEqual(f.file_identity(root / 'download/source.zip')['sha256'], receipt['archive_sha256'])

    def test_metadata_mismatch_downloads_no_body_and_preserves_failure(self):
        body = archive([('demand-reuse-evidence/x', b'bytes')])
        with tempfile.TemporaryDirectory() as folder:
            code, receipt, opener, storage, _ = self.execute(Path(folder), body, lambda run, item: run.update(conclusion='failure'))
            self.assertEqual(code, 1); self.assertEqual(receipt['archive_download_attempts'], 0)
            storage.assert_not_called(); self.assertEqual(opener.open.call_count, 2)

    def test_crc_failure_retains_prefix_but_cannot_mark_inventory_complete(self):
        body = archive([('demand-reuse-evidence/a', b'good'), ('demand-reuse-evidence/b', b'unique-corrupt-body')])
        body = body.replace(b'unique-corrupt-body', b'unique-corrupt-bodx', 1)
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); code, receipt, _, storage, _ = self.execute(root, body)
            self.assertEqual(code, 1); self.assertEqual(receipt['error']['type'], 'BadZipFile')
            self.assertTrue(receipt['archive_whole_sha256_verified']); self.assertFalse(receipt['member_index_complete'])
            self.assertIn('partial_member_index', receipt); storage.assert_called_once()
            self.assertEqual(len((root / 'download/archive-members.jsonl').read_text().splitlines()), 1)


if __name__ == '__main__':
    unittest.main()
