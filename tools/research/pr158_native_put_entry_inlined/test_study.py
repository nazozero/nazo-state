"""New verifier controls only; real payloads/products/compilers are never used."""
import contextlib
import copy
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

import study


class Controls(unittest.TestCase):
    def fixture(self, root):
        registration = copy.deepcopy(study.frozen())
        inputs = study.controller_inputs()
        binaries = {}
        for role in ('baseline','candidate'):
            binaries[role] = {}
            for kind in study.legacy.KINDS:
                relative = Path('shared/wire-driver') if kind == 'wire-driver' else Path(role)/kind
                path = root/relative
                path.parent.mkdir(parents=True,exist_ok=True)
                header = b'\x7fELF\x02\x01'+bytes(10)+(3).to_bytes(2,'little')+(62).to_bytes(2,'little')
                path.write_bytes(header+relative.as_posix().encode())
                binaries[role][kind] = dict(path=relative.as_posix(),bytes=path.stat().st_size,sha256=study.digest(path))
        registration['frozen_binary_pins'] = binaries
        pins = registration['receipt_pins']
        receipt = dict(schema=pins['schema'],profile=pins['profile'],performance_accepted=False,
            rustc='rustc 1.100.0 (synthetic controller control)',compiler_elf={'sha256':pins['compiler_elf_sha256']},
            driver_source_sha256=pins['driver_source_sha256'],build_manifests=pins['build_manifests'],
            controller_inputs=pins['controller_inputs'],github=pins['github'],sources=registration['sources'],
            binaries=binaries,machine_gate=copy.deepcopy(pins['machine_gate_must_remain']),
            machine_dossier_sha256=pins['machine_dossier_sha256'],
            build_anchors={r:dict(source_root='/source/'+r,target_root='/target/'+r,
                first_party_artifacts=[{'fresh':False}],
                source_anchors=[{'source':'/source/'+r+'/src/lib.rs','out_dir':'/target/'+r+'/out'}])
                for r in ('baseline','candidate')})
        review = study.read(study.HERE/'review-template.json')
        review.update(decision='QUALIFIED_FOR_FIRST_SCREEN',reviewed_by='synthetic-control',reviewed_at='synthetic',
            no_prior_measurement_of_this_study=True,controller_input_sha256=study.input_digest(inputs),
            old_gate_failures_acknowledged=copy.deepcopy(receipt['machine_gate']['failures']),
            known_caller_cost_growth=True,static_counts_reviewed=True,
            known_risks_acknowledged=registration['risks_and_boundaries'])
        for route in review['inline_paths'].values():
            route.update(none_direct_replace_one=True,some_out_of_line_helper=True,evidence='synthetic-only')
        for oracle in review['semantic_oracles'].values():
            oracle.update(passed=True,evidence='synthetic-only')
        return registration,receipt,review,inputs

    def bind_synthetic(self, root, registration, receipt, review):
        study.save(root/'receipt.json',receipt)
        value = study.digest(root/'receipt.json')
        registration['receipt_pins']['sha256'] = value
        review['binding_sha256'] = value
        # Only this new verifier's fixture constant changes. No legacy function,
        # receipt file, gate or real payload is patched or executed.
        return patch.object(study,'RECEIPT_SHA',value)

    def test_new_explicit_review_can_qualify_false_old_gate_but_old_verifier_still_rejects(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            registration,receipt,review,inputs = self.fixture(root)
            with self.bind_synthetic(root,registration,receipt,review):
                verified,_ = study.verify_payload(root,review,registration,inputs)
                self.assertFalse(verified['machine_gate']['necessary_conditions_passed'])
                self.assertEqual(len(verified['machine_gate']['failures']),6)
                old_review = dict(schema='native-put-entry-root-review-v1',decision='PASS_FOR_MEASUREMENT',
                    binding_sha256=study.digest(root/'receipt.json'),machine_dossier_sha256=receipt['machine_dossier_sha256'],
                    reviewed_by='synthetic-control',reviewed_at='synthetic')
                with self.assertRaisesRegex(ValueError,'failed machine-code necessary conditions'):
                    study.legacy.verified_payload(root,old_review)

    def test_relabelled_gate_and_no_cost_transfer_claim_are_rejected(self):
        for mutation in ('old_gate','no_transfer','missing_risk','old_review'):
            with self.subTest(mutation=mutation),tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                registration,receipt,review,inputs = self.fixture(root)
                if mutation == 'old_gate': receipt['machine_gate']['necessary_conditions_passed'] = True
                if mutation == 'no_transfer': review['caller_cost_not_transferred'] = True
                if mutation == 'missing_risk': review['known_risks_acknowledged'] = []
                if mutation == 'old_review': review['schema'] = 'native-put-entry-root-review-v1'
                with self.bind_synthetic(root,registration,receipt,review),self.assertRaisesRegex(ValueError,'HOLD'):
                    study.verify_payload(root,review,registration,inputs)

    def test_cached_target_and_foreign_source_anchors_are_rejected(self):
        for mutation in ('fresh','target','source','profile','producer'):
            with self.subTest(mutation=mutation),tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                registration,receipt,review,inputs = self.fixture(root)
                if mutation == 'fresh': receipt['build_anchors']['candidate']['first_party_artifacts'][0]['fresh'] = True
                if mutation == 'target': receipt['build_anchors']['candidate']['target_root'] = '/target/baseline'
                if mutation == 'source': receipt['build_anchors']['candidate']['source_anchors'][0]['source'] = '/source/baseline/src/lib.rs'
                if mutation == 'profile': receipt['profile'] = 'O0'
                if mutation == 'producer': receipt['controller_inputs'] = inputs
                with self.bind_synthetic(root,registration,receipt,review),self.assertRaisesRegex(ValueError,'HOLD'):
                    study.verify_payload(root,review,registration,inputs)

    def test_mutated_receipt_or_elf_and_drifted_new_controller_cannot_pass(self):
        for mutation in ('receipt','elf','new_inputs'):
            with self.subTest(mutation=mutation),tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                registration,receipt,review,inputs = self.fixture(root)
                with self.bind_synthetic(root,registration,receipt,review):
                    if mutation == 'receipt':
                        with (root/'receipt.json').open('a') as stream: stream.write(' ')
                    if mutation == 'elf':
                        path = root/'candidate/server'
                        path.write_bytes(path.read_bytes()[:-1]+b'X')
                    if mutation == 'new_inputs': review['controller_input_sha256'] = '0'*64
                    with self.assertRaisesRegex(ValueError,'HOLD'):
                        study.verify_payload(root,review,registration,inputs)
        initial = study.controller_inputs()
        with patch.object(study,'controller_inputs',return_value={}):
            witness = study.final_input_witness(initial,study.frozen())
        self.assertFalse(witness['new_controller_inputs_unchanged'])

    def test_original_aa_rejection_and_shared_client_headroom_are_unchanged(self):
        with tempfile.TemporaryDirectory() as raw:
            cell = study.legacy.cells(study.legacy.frozen())[0]
            state = SimpleNamespace(output=Path(raw),state={},rows={},topology={},
                plan={'cells':[cell],'schedule':study.contracts.balanced_schedule([cell])},
                plan_sha256='synthetic',remaining=lambda:60)
            harness = SimpleNamespace(run_cell=lambda *args:self.fail('AA-ineligible case executed AB'))
            with contextlib.redirect_stdout(io.StringIO()):
                reports = study.framework.Study.phase(state,'ab',harness,eligible=set())
            self.assertEqual(reports[0]['observed_rows'],0)
        row = dict(surface='tcp4',clients=4,seconds=1,phase='ab',cell_id='synthetic',block=0,role='candidate',
            resource_scopes={f'client-{i}':{'cpu_total_ns':n} for i,n in enumerate((450000000,100000000,400000000,100000000))})
        limit = study.legacy.frozen()['client_capacity_policy']['maximum_observed_busy_fraction_per_client_pin']
        self.assertEqual(limit,.8)
        result = study.legacy.headroom([row],{'tcp_client_pins':{'4':[2,3,2,3]}},limit)[0]
        self.assertTrue(result['service_improvement_interpretation_hold'])
        self.assertAlmostEqual(result['busy_fraction_by_pin'][2],.85)

    def test_real_owned_probe_and_private_entry_require_owner_and_held_lock(self):
        probe = """import sys
from pathlib import Path
sys.path.insert(0,sys.argv[1])
import study
study.LOCAL_LOCK=Path(sys.argv[4])
p=Path(sys.argv[2]); plan=study.read(p)
study.legacy.validate_launch(plan,p,sys.argv[3])
study.validate_held_lock(plan['lock'])
Path(sys.argv[5]).write_text('validated')
"""
        for mutation in ('none','direct','owner','budget','environment','storage','unlocked'):
            with self.subTest(mutation=mutation),tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                output,work = root/'output',root/'work'
                output.mkdir();work.mkdir();storage=work/'storage';storage.mkdir()
                local_lock = root/'no-shared-host-lock'
                with patch.object(study,'LOCAL_LOCK',local_lock):
                    manager = study.heavy_lock(root/'resource.lock',None)
                    identity = manager.__enter__()
                    try:
                        config = study.legacy.frozen()
                        plan = dict(schema=study.PLAN_SCHEMA,registration_sha256=study.digest(study.HERE/'preregistration.json'),
                            new_controller_inputs=study.controller_inputs(),config=config,cells=study.legacy.cells(config),
                            schedule=study.contracts.balanced_schedule(study.legacy.cells(config)),
                            aa_limits={k:list(v) for k,v in study.contracts.AA_LIMITS.items()},ab_review_alerts=study.contracts.AB_ALERTS,
                            maximum_windows=288,budget_seconds=config['measurement_budget_seconds'],clean_driver_environment={},
                            output=str(output),work=str(work),storage=str(storage),lock=identity,
                            directories={k:study.legacy.directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]},
                            owner=dict(pid=os.getpid(),start_ticks=study.legacy.start_ticks(os.getpid())))
                        if mutation == 'owner': plan['owner']['pid'] += 1
                        if mutation == 'budget': plan['budget_seconds'] += 1
                        if mutation == 'environment': plan['clean_driver_environment']['RUSTFLAGS']='-C opt-level=0'
                        if mutation == 'storage': plan['storage']=str(work/'outside')
                        study.save(output/'plan.json',plan)
                        sha=study.digest(output/'plan.json')
                        execution=dict(complete=False,performance_accepted=False,plan_sha256=sha)
                        checkpoint=lambda:study.save(output/'owned-execution.json',execution)
                        checkpoint();marker=root/'validated'
                        command=[sys.executable,'-B','-c',probe,str(study.HERE),str(output/'plan.json'),sha,str(local_lock),str(marker)]
                        if mutation == 'unlocked':
                            manager.__exit__(None,None,None);manager=None
                        if mutation == 'direct':
                            command=[sys.executable,'-B',str(study.HERE/'study.py'),'_measure-child','--plan',str(output/'plan.json'),'--expected-plan-sha256',sha]
                            result=subprocess.run(command,capture_output=True,text=True,timeout=10)
                            self.assertNotEqual(result.returncode,0)
                            self.assertIn('measurement child is not the owned session leader',result.stderr)
                        elif mutation == 'none':
                            study.owned.run_owned(command,root,output,checkpoint,execution,time.monotonic()+10)
                            self.assertTrue(execution['runner']['complete'])
                        else:
                            with self.assertRaisesRegex(ValueError,'runner did not complete'):
                                study.owned.run_owned(command,root,output,checkpoint,execution,time.monotonic()+10)
                        self.assertEqual(marker.exists(),mutation=='none')
                    finally:
                        if manager is not None: manager.__exit__(None,None,None)

    def test_failed_writer_storage_is_preserved_without_reading_active_data(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw);storage=root/'storage';storage.mkdir()
            with self.assertRaisesRegex(RuntimeError,'writer state unknown'):
                with study.legacy.retaining_cell_directory(SimpleNamespace(storage=storage),root/'out','failure') as directory:
                    (directory/'state').write_text('preserve')
                    raise RuntimeError('writer state unknown')
            self.assertEqual((directory/'state').read_text(),'preserve')
            self.assertFalse((root/'out/raw').exists())
            self.assertTrue((root/'out/retained-failures/failure.json').is_file())


if __name__ == '__main__':
    unittest.main()
