"""No network or product execution: valid and malformed original-evidence fixtures."""
import copy
import hashlib
import json
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import inspect_demand_failure as inspector


class FailureInspectionControls(unittest.TestCase):
    def metadata(self):
        c = inspector.CASE
        run = {'id': c['run_id'], 'head_sha': c['head_sha'], 'head_branch': c['head_branch'],
            'status': 'completed', 'conclusion': 'failure', 'repository': {'full_name': 'nazozero/nazo-state'}}
        artifact = {'id': c['artifact_id'], 'name': c['artifact_name'], 'size_in_bytes': c['archive_bytes'],
            'expired': False, 'digest': 'sha256:' + c['archive_sha256'],
            'workflow_run': {'id': c['run_id'], 'head_sha': c['head_sha']}}
        return run, artifact

    def test_requires_actual_failure_and_exact_artifact(self):
        run, artifact = self.metadata()
        inspector.validate_metadata(inspector.CASE, run, artifact)
        for key, value in [('conclusion', 'success'), ('head_sha', '0' * 40), ('status', 'in_progress')]:
            changed = copy.deepcopy(run); changed[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                inspector.validate_metadata(inspector.CASE, changed, artifact)
        altered = copy.deepcopy(artifact); altered['digest'] = 'sha256:' + '0' * 64
        with self.assertRaises(ValueError):
            inspector.validate_metadata(inspector.CASE, run, altered)

    def test_rejects_unsafe_duplicate_and_nonregular_paths(self):
        for name in ['../escape', '/absolute', 'a/../b', 'a\\b', 'a//b']:
            with self.subTest(name=name), self.assertRaises(ValueError):
                inspector.validate_members([zipfile.ZipInfo(name)])
        regular = zipfile.ZipInfo('one')
        with self.assertRaises(ValueError):
            inspector.validate_members([regular, regular])
        link = zipfile.ZipInfo('link'); link.external_attr = (stat.S_IFLNK | 0o777) << 16
        with self.assertRaises(ValueError):
            inspector.validate_members([link])

    def fixture(self, root, large=False):
        path = root / 'source.zip'
        prefix = inspector.ROOT + '/'
        bodies = {
            prefix + 'manifest.json': json.dumps({'status': 'partial', 'demand_ab_started': False,
                'builds': {'parent': {}, 'candidate': {}}, 'commands': [{'name': 'demand-aa-panel', 'exit_code': 1}]}).encode(),
            prefix + 'demand-aa/partial.json': b'{"status":"partial","failed_cell":7,"error":"fixture failure"}',
            prefix + 'demand-aa/runs.jsonl': b'{"cell":0,"status":"ok"}\n{"cell":7,"status":"partial","error":"fixture failure"}\n',
            prefix + 'demand-aa/cell-0000/command.json': b'{"exit_code":0}',
            prefix + 'demand-aa/cell-0007/command.json': b'{"exit_code":1}',
            prefix + 'demand-aa/cell-0007/driver.stderr': b'original panic\n',
            prefix + 'demand-aa/cell-0007/driver.stdout': b'x' * 512 if large else b'',
            prefix + 'candidate/server': b'\x7fELF original body fixture',
        }
        with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
            for name, body in bodies.items():
                archive.writestr(name, body)
        return path, bodies

    def test_hashes_unselected_elf_and_keeps_actual_failure_prefix(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); archive, bodies = self.fixture(root)
            inspector.extract_evidence(archive, root / 'unpacked')
            receipt = json.loads((root / 'inspection-receipt.json').read_text())
            self.assertEqual(receipt['status'], 'inspected')
            self.assertEqual(receipt['selected_cells'], [0, 7])
            index = [json.loads(line) for line in (root / 'archive-members.jsonl').read_text().splitlines()]
            self.assertEqual({row['path']: row['sha256'] for row in index},
                {name: hashlib.sha256(body).hexdigest() for name, body in bodies.items()})
            self.assertFalse((root / 'unpacked' / inspector.ROOT / 'candidate/server').exists())
            summary = json.loads((root / 'failure-summary.json').read_text())
            self.assertEqual(summary['observed_rows'], 2)
            self.assertEqual(summary['last_row']['cell'], 7)
            self.assertFalse(summary['metrics_acceptance_claimed'])
            self.assertEqual(summary['source_conclusion'], 'failure')

    def test_selected_oversize_is_explicit_partial_but_all_members_still_hashed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); archive, bodies = self.fixture(root, large=True)
            with patch.object(inspector, 'MAX_SELECTED_FILE', 256), self.assertRaises(ValueError):
                inspector.extract_evidence(archive, root / 'unpacked')
            receipt = json.loads((root / 'inspection-receipt.json').read_text())
            self.assertEqual(receipt['status'], 'incomplete')
            self.assertTrue(any('not fully extracted' in item for item in receipt['findings']))
            index = [json.loads(line) for line in (root / 'archive-members.jsonl').read_text().splitlines()]
            self.assertEqual(len(index), len(bodies))
            self.assertTrue(all(item['fully_hashed'] for item in index))
            self.assertTrue((root / 'unpacked' / inspector.ROOT / 'demand-aa/cell-0007/driver.stderr').is_file())

    def test_corrupt_selected_json_keeps_raw_bytes_and_refuses_complete_inspection(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); archive = root / 'source.zip'
            with zipfile.ZipFile(archive, 'w') as stream:
                stream.writestr(inspector.ROOT + '/manifest.json', b'not-json')
            with self.assertRaises(ValueError):
                inspector.extract_evidence(archive, root / 'unpacked')
            self.assertEqual((root / 'unpacked' / inspector.ROOT / 'manifest.json').read_bytes(), b'not-json')
            receipt = json.loads((root / 'inspection-receipt.json').read_text())
            self.assertTrue(any('summary parse failed' in item for item in receipt['findings']))

    def test_archive_resource_bounds_are_explicit(self):
        member = zipfile.ZipInfo('body'); member.file_size = inspector.MAX_EXPANDED_BYTES + 1
        with self.assertRaises(ValueError):
            inspector.validate_members([member])
        with patch.object(inspector, 'MAX_MEMBERS', 1), self.assertRaises(ValueError):
            inspector.validate_members([zipfile.ZipInfo('a'), zipfile.ZipInfo('b')])


if __name__ == '__main__':
    unittest.main()
