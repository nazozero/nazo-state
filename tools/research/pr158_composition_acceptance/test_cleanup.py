"""Four small storage/entry controls; no compiler, network, or product execution."""
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import common
import study


class StorageControls(unittest.TestCase):
    def test_success_archives_and_hashes_before_removing_only_owned_storage(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            storage, output = root / 'storage', root / 'output'
            storage.mkdir()
            unrelated = storage / 'unrelated'
            unrelated.mkdir()
            (unrelated / 'keep').write_bytes(b'not this cell')
            original_remove = shutil.rmtree
            stopped = False
            removed = []

            def remove(directory):
                self.assertTrue(stopped)
                ledger = common.read(output / 'raw' / 'success' / 'files.json')
                self.assertTrue(ledger['complete'])
                self.assertFalse(ledger['failed'])
                self.assertEqual(ledger['files']['state.wal']['sha256'], common.sha(directory / 'state.wal'))
                self.assertFalse(ledger['files']['state.wal']['payload_retained'])
                self.assertEqual((output / 'raw' / 'success' / 'result.json').read_bytes(), b'{}\n')
                self.assertNotEqual(directory, unrelated)
                removed.append(directory)
                original_remove(directory)

            with patch.object(study.shutil, 'rmtree', side_effect=remove):
                with study.cell_directory(SimpleNamespace(storage=storage), output, 'success') as directory:
                    (directory / 'state.wal').write_bytes(b'bounded WAL fixture')
                    (directory / 'result.json').write_bytes(b'{}\n')
                    stopped = True
            self.assertEqual(removed, [directory])
            self.assertFalse(directory.exists())
            self.assertTrue((output / 'raw' / 'success' / 'files.json').is_file())
            self.assertEqual((unrelated / 'keep').read_bytes(), b'not this cell')

    def test_body_failure_retains_storage_and_original_exception(self):
        for pointer_error in (False, True):
            with self.subTest(pointer_error=pointer_error), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                storage, output = root / 'storage', root / 'output'
                storage.mkdir()
                original = RuntimeError('original cell failure')
                save = study.save

                def retain(*args, **kwargs):
                    if pointer_error:
                        raise OSError('pointer write failed')
                    return save(*args, **kwargs)

                with patch.object(study, 'save', side_effect=retain), \
                        patch.object(study.measurement, 'archive_cell') as archive, \
                        patch.object(study.shutil, 'rmtree') as remove:
                    with self.assertRaises(RuntimeError) as raised:
                        with study.cell_directory(SimpleNamespace(storage=storage), output, 'failed') as directory:
                            (directory / 'state.wal').write_bytes(b'failed cell evidence')
                            raise original
                    self.assertIs(raised.exception, original)
                    archive.assert_not_called()
                    remove.assert_not_called()
                self.assertEqual((directory / 'state.wal').read_bytes(), b'failed cell evidence')
                if pointer_error:
                    self.assertIn('pointer write failed', original.__notes__[0])
                else:
                    pointer = common.read(output / 'retained-failures' / 'failed.json')
                    self.assertEqual(pointer['path'], str(directory))
                    self.assertEqual(pointer['failure'], repr(original))
                    self.assertTrue(pointer['outer_quiescence_required'])

    def test_archive_cleanup_or_identity_failure_cannot_complete(self):
        for failure in ('archive', 'cleanup', 'cleanup-noop', 'identity'):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                storage, output = root / 'storage', root / 'output'
                storage.mkdir()
                original = OSError(failure + ' failed')
                archive = study.measurement.archive_cell
                identity = study.r2.directory_identity

                def retain(*args, **kwargs):
                    if failure == 'archive':
                        raise original
                    return archive(*args, **kwargs)

                def remove(directory):
                    if failure == 'cleanup':
                        raise original
                    if failure != 'cleanup-noop':
                        self.fail('unowned or unarchived storage reached removal')

                with patch.object(study.measurement, 'archive_cell', side_effect=retain) as archived, \
                        patch.object(study.shutil, 'rmtree', side_effect=remove) as removed:
                    with self.assertRaises((OSError, ValueError)) as raised:
                        with study.cell_directory(SimpleNamespace(storage=storage), output, failure) as directory:
                            (directory / 'state.wal').write_bytes(b'preserve on failure')
                            if failure == 'identity':
                                # Replacement at the same path must not be deleted.
                                directory.rename(storage / 'original-owned')
                                directory.mkdir()
                    if failure in ('archive', 'cleanup'):
                        self.assertIs(raised.exception, original)
                    if failure in ('archive', 'identity'):
                        removed.assert_not_called()
                    if failure == 'identity':
                        archived.assert_not_called()
                        self.assertNotEqual(identity(directory), identity(storage / 'original-owned'))
                self.assertTrue(directory.is_dir())
                if failure in ('cleanup', 'cleanup-noop'):
                    self.assertTrue(common.read(output / 'raw' / failure / 'files.json')['complete'])

    def test_checked_in_hold_precedes_any_new_execution(self):
        self.assertFalse(common.config()['source_build_enabled'])
        with self.assertRaisesRegex(ValueError, 'exact composition source CI'):
            common.source_gate(common.config())
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            argv = ['study.py', 'build', '--output', str(root / 'out'), '--work', str(root / 'work'),
                    '--lock-path', str(root / 'lock')]
            with patch('sys.argv', argv), patch.object(study, 'Build') as build, \
                    patch.object(study.r2, 'heavy_lock') as lock:
                with self.assertRaisesRegex(ValueError, 'exact composition source CI'):
                    study.main()
                build.assert_not_called()
                lock.assert_not_called()
            self.assertEqual(list(root.iterdir()), [])


if __name__ == '__main__':
    unittest.main()
