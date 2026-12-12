"""Controller controls only: synthetic payloads and owned Python probes, no Rust."""
import contextlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import framework
import owned
import study


class Controls(unittest.TestCase):
    def payload(self, root):
        config = study.frozen()
        binaries = {}
        for role in study.SOURCES:
            binaries[role] = {}
            for kind in study.KINDS:
                relative = Path('shared/wire-driver') if kind == 'wire-driver' else Path(role)/kind
                path = root/relative
                path.parent.mkdir(parents=True, exist_ok=True)
                header = b'\x7fELF\x02\x01' + bytes(12) + (62).to_bytes(2, 'little')
                path.write_bytes(header + relative.as_posix().encode())
                binaries[role][kind] = dict(path=relative.as_posix(), bytes=path.stat().st_size,
                                            sha256=framework.digest(path))
        receipt = dict(schema='pr158-typed-lifecycle-frozen-elf-v2', controller_inputs=study.input_identities(),
                       sources=config['sources'], profile=study.contracts.PROFILE, performance_accepted=False,
                       architecture='x86_64', binaries=binaries, compiler_elf=dict(path='/compiler/rustc', sha256='synthetic'),
                       cache_oracles={}, build_manifests={}, link_inputs={},
                       build_anchors={r:dict(source_root='/source/'+r, target_root='/target/'+r,
                           first_party_artifacts=[dict(fresh=False)]) for r in study.SOURCES})
        provenance = study.read(study.HERE/'cache-oracles/provenance.json')
        for role, pin in study.SOURCES.items():
            target = Path('/target')/role
            deps = target/'release/deps'
            records = {kind:dict(record, path=str(root/record['path']), retained_path=record['path'],
                        source_path=str(Path('/work/drivers')/role/kind)) for kind,record in binaries[role].items()}
            linked, artifacts, files = {}, [], []
            for name in study.EXTERNS:
                rlib = deps/('lib'+name+'.rlib')
                relative = 'builds/'+role+'/rlibs/'+rlib.name
                linked[name] = dict(source_path=str(rlib), retained_path=relative, bytes=1, sha256=role+'-'+name)
                artifacts.append(dict(target=dict(name=name), filenames=[str(rlib), str(rlib.with_suffix('.rmeta'))]))
                files.append(dict(path=relative, source_paths=[str(rlib)], bytes=1, sha256=linked[name]['sha256']))
            ledger = dict(schema='pr158-stock-link-inputs-v1', role=role, target=str(target), complete=True, files=files)
            ledger_path = root/'builds'/role/'link-inputs.json'
            study.save(ledger_path, ledger)
            binding = dict(path=str(ledger_path.relative_to(root)), sha256=framework.digest(ledger_path), complete=True)
            cache = dict(complete=True, provenance_sha256=framework.digest(study.HERE/'cache-oracles/provenance.json'), cases={})
            server_argv = ['/compiler/rustc', '--crate-name', 'nazo_state_server', '--out-dir', str(deps)]
            server_argv += [x for name in study.EXTERNS if name != 'nazo_state_server'
                           for x in ('--extern', name+'='+str(deps/('lib'+name+'.rmeta')))]
            manifest = dict(complete=True, extra_inputs_complete=True, source=dict(head=pin['sha'], tree=pin['tree'], dirty=False),
                profile=receipt['profile'], compiler_elf=receipt['compiler_elf'], build_anchors=receipt['build_anchors'][role],
                binaries=records, linked_rlibs=linked, artifacts=artifacts, retained_link_inputs=binding, cache_oracles=cache,
                actual_rustc_commands=[dict(crate='nazo_state_server', kind='lib', argv=server_argv)])
            for kind in ('embedded','tcp'):
                label = 'cache-'+kind+'-oracle'
                binary = records[label]
                names = provenance['direct_externs'][kind]
                exact = provenance['exact_tests'][kind]
                binary['linked_rlibs'] = {name:linked[name]['sha256'] for name in names}
                binary['actual_command'] = ['/compiler/rustc', '--test', *study.contracts.DRIVER_FLAGS,
                    '--crate-name', 'pr158_cache_'+kind+'_oracle', '-L', 'dependency='+str(deps)]
                binary['actual_command'] += [x for name in names for x in ('--extern', name+'='+linked[name]['source_path'])]
                binary['actual_command'] += [str(study.HERE/'cache-oracles'/(kind+'.rs')), '-o', binary['source_path']]
                case = dict(exact=exact, passed=True, elf_sha256=binary['sha256'], server_sha256=records['server']['sha256'])
                for phase, argv, text in (
                        ('link', binary['actual_command'], ''),
                        ('list', [binary['path'],'--list','--format','terse'], exact+': test\n'),
                        ('exact', [binary['path'],exact,'--exact','--test-threads=1','--nocapture','--color','never'],
                         'test '+exact+' ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n')):
                    stdout = root/'commands'/('001-'+role+'-'+label+'-'+phase+'.stdout')
                    stdout.parent.mkdir(exist_ok=True)
                    stdout.write_text(text)
                    output = dict(path=str(stdout.relative_to(root)), bytes=stdout.stat().st_size, sha256=framework.digest(stdout))
                    meta = dict(command=argv, cwd=str(study.ROOT), exit=0, timeout=False, quiescent=True, stdout=output,
                        command_environment=dict(NAZO_SERVER_UNDER_TEST=records['server']['path'],
                            NAZO_TEST_DATA_ROOT=str(root/'oracle-data'/role/kind)))
                    study.save(stdout.with_suffix('.json'), meta)
                    if phase != 'link':
                        key = 'listing' if phase == 'list' else 'output'
                        case.update({key+'_path':output['path'], key+'_sha256':output['sha256']})
                cache['cases'][kind] = case
            manifest_path = root/'builds'/role/'manifest.json'
            study.save(manifest_path, manifest)
            receipt['build_manifests'][role] = framework.digest(manifest_path)
            receipt['cache_oracles'][role], receipt['link_inputs'][role] = cache, binding
        review = dict(schema='pr158-typed-lifecycle-measure-review-v1', decision='PASS_FOR_MEASUREMENT',
                      reviewed_by='synthetic-controller-control', reviewed_at='synthetic',
                      actual_default_profile_and_fresh_inputs_reviewed=True,
                      source_correctness={r:dict(**pin, passed=True, evidence='synthetic-only')
                                          for r,pin in study.SOURCES.items()})
        return receipt, review

    def seal(self, root, receipt, review):
        study.save(root/'receipt.json', receipt)
        review['payload_receipt_sha256'] = framework.digest(root/'receipt.json')

    def test_old_cached_or_aliased_source_cannot_enter_measurement(self):
        for mutation in ('none', 'fresh', 'target', 'source'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                receipt, review = self.payload(root)
                if mutation == 'fresh':
                    receipt['build_anchors']['candidate']['first_party_artifacts'][0]['fresh'] = True
                elif mutation == 'target':
                    receipt['build_anchors']['candidate']['target_root'] = receipt['build_anchors']['baseline']['target_root']
                elif mutation == 'source':
                    receipt['sources']['candidate']['sha'] = '35d733bd7d4b9d13539ef72d1902ce5999ac81ae'
                self.seal(root, receipt, review)
                if mutation == 'none':
                    study.verified_payload(root, review)
                else:
                    with self.assertRaisesRegex(ValueError, 'HOLD'):
                        study.verified_payload(root, review)

    def test_mutated_elf_or_helper_is_rejected_before_execution(self):
        for mutation in ('server', 'demand-driver', 'controller'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                receipt, review = self.payload(root)
                if mutation == 'controller':
                    receipt['controller_inputs']['study.py']['sha256'] = '0'*64
                self.seal(root, receipt, review)
                if mutation != 'controller':
                    path = root/'candidate'/mutation
                    path.write_bytes(path.read_bytes()[:-1] + b'X')
                with self.assertRaisesRegex(ValueError, 'HOLD'):
                    study.verified_payload(root, review)

    def test_missing_review_or_failed_correctness_cannot_become_adoption(self):
        for mutation in ('review', 'correctness', 'cache', 'crossed-cache-output'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                receipt, review = self.payload(root)
                if mutation == 'review':
                    review['decision'] = 'HOLD'
                elif mutation == 'correctness':
                    review['source_correctness']['candidate']['passed'] = False
                elif mutation == 'cache':
                    receipt['cache_oracles']['candidate']['complete'] = False
                else:
                    # Even a newly sealed manifest/receipt cannot substitute the
                    # parent's output for the candidate's exact invocation.
                    parent = receipt['cache_oracles']['baseline']['cases']['embedded']
                    candidate = receipt['cache_oracles']['candidate']['cases']['embedded']
                    candidate.update({key:parent[key] for key in ('output_path','output_sha256')})
                    path = root/'builds/candidate/manifest.json'
                    manifest = study.read(path)
                    manifest['cache_oracles'] = receipt['cache_oracles']['candidate']
                    study.save(path, manifest)
                    receipt['build_manifests']['candidate'] = framework.digest(path)
                self.seal(root, receipt, review)
                reason = 'cache output belongs to another command or arm' if mutation == 'crossed-cache-output' else 'HOLD'
                with self.assertRaisesRegex(ValueError, reason):
                    study.verified_payload(root, review)

    def test_original_aa_ineligible_cell_has_zero_ab_invocations(self):
        with tempfile.TemporaryDirectory() as raw:
            cell = study.cells()[0]
            state = SimpleNamespace(output=Path(raw), state={}, rows={}, topology={},
                plan={'cells':[cell], 'schedule':study.contracts.balanced_schedule([cell])},
                plan_sha256='synthetic', remaining=lambda:60)
            harness = SimpleNamespace(run_cell=lambda *args:self.fail('AA-ineligible cell attempted AB'))
            with contextlib.redirect_stdout(io.StringIO()):
                reports = framework.Study.phase(state, 'ab', harness, eligible=set())
            self.assertEqual(reports[0]['observed_rows'], 0)
            self.assertFalse(reports[0]['aa_eligible'])

    def test_owned_launch_rejects_direct_entry_and_mutated_control_boundaries(self):
        probe = """import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import study
study.LOCAL_LOCK = Path(sys.argv[4])
plan_path = Path(sys.argv[2])
study.validate_launch(study.read(plan_path), plan_path, sys.argv[3])
Path(sys.argv[5]).write_text('validated')
"""
        for mutation in ('none', 'direct', 'owner', 'budget', 'environment', 'storage', 'unlocked'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                output, work = root/'output', root/'work'
                output.mkdir()
                work.mkdir()
                storage = work/'storage'
                storage.mkdir()
                local_lock = root/'no-shared-host-lock'
                with patch.object(study, 'LOCAL_LOCK', local_lock):
                    manager = study.heavy_lock(root/'resource.lock', None)
                    identity = manager.__enter__()
                    try:
                        plan = dict(budget_seconds=study.frozen()['measurement_budget_seconds'],
                                    driver_environment={}, output=str(output), work=str(work), storage=str(storage),
                                    directories={k:study.directory_identity(p) for k,p in
                                                 [('output',output),('work',work),('storage',storage)]},
                                    owner=dict(pid=os.getpid(), start_ticks=study.start_ticks(os.getpid())), lock=identity)
                        plan.update(schema='pr158-typed-lifecycle-ordinary-measure-v1',
                                    performance_accepted=False, config=study.frozen(), cells=study.cells(),
                                    schedule=study.contracts.balanced_schedule(study.cells()),
                                    aa_limits={k:list(v) for k,v in study.contracts.AA_LIMITS.items()},
                                    ab_review_alerts=study.contracts.AB_ALERTS, pairs_per_phase=4, maximum_windows=240)
                        if mutation == 'owner': plan['owner']['pid'] += 1
                        if mutation == 'budget': plan['budget_seconds'] += 1
                        if mutation == 'environment': plan['driver_environment']['RUSTFLAGS'] = '-C opt-level=0'
                        if mutation == 'storage': plan['storage'] = str(work/'outside')
                        study.save(output/'plan.json', plan)
                        plan_sha = framework.digest(output/'plan.json')
                        execution = dict(complete=False, performance_accepted=False, plan_sha256=plan_sha)
                        checkpoint = lambda:study.save(output/'owned-execution.json', execution)
                        checkpoint()
                        marker = root/'validated'
                        command = [sys.executable, '-B', '-c', probe, str(study.HERE),
                                   str(output/'plan.json'), plan_sha, str(local_lock), str(marker)]
                        if mutation == 'unlocked':
                            manager.__exit__(None, None, None)
                            manager = None
                        if mutation == 'direct':
                            command = [sys.executable, '-B', str(study.HERE/'study.py'), '_measure-child',
                                       '--plan', str(output/'plan.json'), '--expected-plan-sha256', plan_sha]
                            result = subprocess.run(command, capture_output=True, text=True, timeout=10)
                            self.assertNotEqual(result.returncode, 0)
                            self.assertIn('measurement child is not the owned session leader', result.stderr)
                        elif mutation == 'none':
                            owned.run_owned(command, root, output, checkpoint, execution, time.monotonic()+10)
                            self.assertTrue(execution['runner']['complete'])
                            self.assertTrue(execution['runner']['quiescent'])
                        else:
                            with self.assertRaisesRegex(ValueError, 'runner did not complete'):
                                owned.run_owned(command, root, output, checkpoint, execution, time.monotonic()+10)
                        self.assertEqual(marker.exists(), mutation == 'none')
                    finally:
                        if manager is not None:
                            manager.__exit__(None, None, None)

    def test_failure_storage_is_retained_until_outer_quiescence(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            storage = root/'storage'
            storage.mkdir()
            with self.assertRaisesRegex(RuntimeError, 'writer state unknown'):
                with study.retaining_directory(SimpleNamespace(storage=storage), root/'out', 'failure') as directory:
                    (directory/'state').write_text('preserve')
                    raise RuntimeError('writer state unknown')
            self.assertEqual((directory/'state').read_text(), 'preserve')
            self.assertFalse((root/'out/raw').exists())
            self.assertTrue((root/'out/retained-failures/failure.json').is_file())


if __name__ == '__main__':
    unittest.main()
