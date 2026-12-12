"""Small controls for the observed stock-input failure; no compiler/product run."""
import copy
import json
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest

import stock_inputs


TRACE_TARGET = Path('/home/runner/work/_temp/pr158-typed-lifecycle-build-work/targets/baseline')
TRACE_AUDIT = Path('/workspace/scratch/c381dc448f24/typed-stock-48978302585/audit-original/builds/baseline/manifest.json')
# Original run48978302585 manifest SHA256:
# 7c42684e74b6ebf5523ccee2867084517aa29246e9a51480cdec8013adc9a1b0


def observed_fixture():
    """Exact runtime/host serde identities from the frozen original audit."""
    runtime = TRACE_TARGET / 'release/build/serde_json/3db8d7fb98fbf07e/out/libserde_json-3db8d7fb98fbf07e'
    host = TRACE_TARGET / 'release/build/serde_json/43deeeba21c1064a/out/libserde_json-43deeeba21c1064a'
    server_out = TRACE_TARGET / 'release/build/nazo-state-server/f373eaeb59a97d08/out'
    artifact = lambda stem, opt, features: dict(target={'name': 'serde_json'},
        filenames=[str(stem) + '.rlib', str(stem) + '.rmeta'],
        profile={'opt_level': opt}, features=features)
    return dict(actual_rustc_commands=[dict(crate='nazo_state_server', kind='lib', argv=[
        'rustc', '--crate-name', 'nazo_state_server', '--out-dir', str(server_out),
        '-C', 'extra-filename=-f373eaeb59a97d08', '--extern', 'serde_json=' + str(runtime) + '.rmeta'])],
        artifacts=[artifact(host, '0', ['default', 'std']),
                   artifact(runtime, '3', ['alloc', 'default', 'indexmap', 'preserve_order', 'std'])]), runtime


class SelectionControls(unittest.TestCase):
    def test_observed_two_serde_artifacts_follow_actual_extern_not_profile(self):
        manifest, runtime = observed_fixture()
        self.assertEqual(stock_inputs.select_runtime_rlib(manifest, 'serde_json', TRACE_TARGET), Path(str(runtime) + '.rlib'))
        manifest['artifacts'].reverse()
        for row in manifest['artifacts']:
            row['profile']['opt_level'] = '0'
        self.assertEqual(stock_inputs.select_runtime_rlib(manifest, 'serde_json', TRACE_TARGET), Path(str(runtime) + '.rlib'))

    @unittest.skipUnless(TRACE_AUDIT.is_file(), 'original immutable audit is external to the portable helper')
    def test_actual_original_audit_five_runtime_inputs(self):
        manifest = json.loads(TRACE_AUDIT.read_text())
        for name in ('nazo_state', 'nazo_state_server', 'serde_json', 'sha1', 'libc'):
            selected = stock_inputs.select_runtime_rlib(manifest, name, TRACE_TARGET)
            self.assertTrue(selected.is_relative_to(TRACE_TARGET))
        selected = stock_inputs.select_runtime_rlib(manifest, 'serde_json', TRACE_TARGET)
        self.assertEqual(selected.name, 'libserde_json-3db8d7fb98fbf07e.rlib')

    def test_foreign_path_or_ambiguous_artifact_cannot_pass(self):
        manifest, _ = observed_fixture()
        other = copy.deepcopy(manifest)
        other['actual_rustc_commands'][0]['argv'][-1] = 'serde_json=/foreign/libserde_json.rmeta'
        with self.assertRaisesRegex(ValueError, 'escaped'):
            stock_inputs.select_runtime_rlib(other, 'serde_json', TRACE_TARGET)
        manifest['artifacts'].append(copy.deepcopy(manifest['artifacts'][1]))
        with self.assertRaisesRegex(ValueError, 'exactly one'):
            stock_inputs.select_runtime_rlib(manifest, 'serde_json', TRACE_TARGET)

    def test_server_uses_its_actual_output_and_bound_service_source(self):
        manifest, _ = observed_fixture()
        out = Path(manifest['actual_rustc_commands'][0]['argv'][4])
        rlib = TRACE_TARGET / 'release/libnazo_state_server.rlib'
        manifest['artifacts'].append(dict(target={'name': 'nazo_state_server'}, filenames=[
            str(out / 'libnazo_state_server-f373eaeb59a97d08.rmeta'), str(rlib)]))
        manifest['linked_rlibs'] = {'nazo_state_server': {'source_path': str(rlib)}}
        self.assertEqual(stock_inputs.select_runtime_rlib(manifest, 'nazo_state_server', TRACE_TARGET), rlib)
        manifest['linked_rlibs']['nazo_state_server']['source_path'] = str(TRACE_TARGET / 'wrong.rlib')
        with self.assertRaisesRegex(ValueError, 'disagree'):
            stock_inputs.select_runtime_rlib(manifest, 'nazo_state_server', TRACE_TARGET)


class RetentionControls(unittest.TestCase):
    def study(self, root):
        work, output = root / 'work', root / 'output'
        target = work / 'targets/baseline'
        target.mkdir(parents=True)
        output.mkdir()
        return SimpleNamespace(work=work, output=output, target=target, manifests={})

    def test_partial_stdout_retains_all_link_types_and_reuses_existing_hash(self):
        with tempfile.TemporaryDirectory() as raw:
            study = self.study(Path(raw))
            paths = []
            for extension in ('.rlib', '.rmeta', '.so', '.a'):
                path = study.target / ('libfixture' + extension)
                path.write_bytes(('synthetic' + extension).encode())
                paths.append(str(path))
            (study.target / 'do-not-retain.rs').write_text('not an input')
            commands = study.output / 'commands'
            commands.mkdir()
            (commands / '015-cargo-baseline.stdout').write_text(json.dumps(dict(
                reason='compiler-artifact', target={'name': 'fixture'}, filenames=paths)) + '\n' +
                json.dumps(dict(reason='build-finished', success=False)) + '\n')
            first = stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertFalse(first['complete'])
            self.assertEqual(first['status'], 'partial')
            self.assertEqual(len(first['files']), 4)
            for row in first['files']:
                self.assertEqual((study.output / row['path']).stat().st_ino, Path(row['source_paths'][0]).stat().st_ino)
            second = stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertTrue(all(row['reused'] for row in second['files']))
            self.assertFalse((study.output / 'builds/baseline/rlibs/do-not-retain.rs').exists())

    def test_complete_manifest_duplicate_content_missing_and_other_arm(self):
        with tempfile.TemporaryDirectory() as raw:
            study = self.study(Path(raw))
            one, two = study.target / 'a/libsame.rlib', study.target / 'b/libsame.rlib'
            one.parent.mkdir(); two.parent.mkdir()
            one.write_bytes(b'same'); two.write_bytes(b'same')
            artifact = dict(filenames=[str(one), str(two)])
            study.manifests['baseline'] = dict(complete=True, artifacts=[artifact])
            report = stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertTrue(report['complete'])
            self.assertEqual(len(report['files']), 1)
            self.assertEqual(len(report['files'][0]['source_paths']), 2)
            artifact['filenames'].append(str(study.target / 'missing.rmeta'))
            report = stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertFalse(report['complete'])
            self.assertEqual(len(report['missing']), 1)
            artifact['filenames'].append(str(study.work / 'targets/candidate/foreign.rlib'))
            with self.assertRaisesRegex(ValueError, 'escaped'):
                stock_inputs.retain_link_inputs(study, 'baseline')

    def test_truncated_final_record_preserves_prior_inputs_and_full_malformed_fails(self):
        with tempfile.TemporaryDirectory() as raw:
            study = self.study(Path(raw))
            source = study.target / 'libprior.rlib'
            source.write_bytes(b'prior complete artifact')
            commands = study.output / 'commands'
            commands.mkdir()
            stdout = commands / '015-cargo-baseline.stdout'
            prefix = json.dumps(dict(reason='compiler-artifact', filenames=[str(source)])) + '\n'
            stdout.write_text(prefix + '{"reason":"compiler-artifact","filenames":[')
            report = stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertFalse(report['complete'])
            self.assertEqual(report['status'], 'partial')
            self.assertEqual(len(report['errors']), 1)
            self.assertEqual(len(report['files']), 1)
            retained = study.output / report['files'][0]['path']
            self.assertEqual(source.stat().st_ino, retained.stat().st_ino)
            stdout.write_text(prefix + '{"reason":bad}\n')
            with self.assertRaises(json.JSONDecodeError):
                stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertEqual(retained.read_bytes(), source.read_bytes())

    def test_conflict_preserves_destination_and_original_exception_chain(self):
        with tempfile.TemporaryDirectory() as raw:
            study = self.study(Path(raw))
            path = study.target / 'libfixture.rlib'; path.write_bytes(b'new')
            study.manifests['baseline'] = dict(complete=True, artifacts=[{'filenames': [str(path)]}])
            retained = study.output / 'builds/baseline/rlibs'
            retained.mkdir(parents=True)
            destination = retained / path.name; destination.write_bytes(b'old')
            with self.assertRaisesRegex(ValueError, 'conflict') as caught:
                try:
                    raise RuntimeError('original build failure')
                finally:
                    stock_inputs.retain_link_inputs(study, 'baseline')
            self.assertIsInstance(caught.exception.__context__, RuntimeError)
            self.assertEqual(str(caught.exception.__context__), 'original build failure')
            self.assertEqual(destination.read_bytes(), b'old')
            ledger = json.loads((retained.parent / 'link-inputs.json').read_text())
            self.assertFalse(ledger['complete'])
            self.assertEqual(len(ledger['errors']), 1)


if __name__ == '__main__':
    unittest.main()
