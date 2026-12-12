"""Negative controls for the adapter only; no product, compiler or ELF is run."""
import contextlib
import copy
import io
import json
from pathlib import Path
import tempfile
import struct
from types import SimpleNamespace
import unittest

import framework
import machine
import study


class Controls(unittest.TestCase):
    def payload(self, root):
        config = study.frozen()
        binaries = {}
        for role in ('baseline', 'candidate'):
            binaries[role] = {}
            for kind in study.KINDS:
                relative = Path('shared/wire-driver') if kind == 'wire-driver' else Path(role)/kind
                path = root/relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'\x7fELF' + relative.as_posix().encode())
                binaries[role][kind] = dict(path=relative.as_posix(), bytes=path.stat().st_size, sha256=machine.sha(path))
        receipt = dict(schema='native-put-entry-frozen-elf-v1', controller_inputs=study.input_identities(),
                       sources=config['sources'], profile=study.contracts.PROFILE, performance_accepted=False,
                       binaries=binaries, machine_dossier_sha256='a'*64,
                       machine_gate=dict(necessary_conditions_passed=True, failures=[]),
                       build_anchors={r:dict(source_root='/source/'+r, target_root='/target/'+r,
                           first_party_artifacts=[dict(fresh=False)]) for r in ('baseline','candidate')})
        review = dict(schema='native-put-entry-root-review-v1', decision='PASS_FOR_MEASUREMENT',
                      machine_dossier_sha256='a'*64, reviewed_by='synthetic-test-only', reviewed_at='synthetic',
                      code_checks={k:dict(none_branch_skips_general_frame=True, some_helper_is_out_of_line=True,
                          caller_cost_not_transferred=True, evidence_notes='synthetic-test-only') for k in ('server','commands-driver')},
                      semantic_oracles={r:dict(**s, passed=True, evidence='synthetic-test-only') for r,s in config['sources'].items()})
        return receipt, review

    def seal(self, root, receipt, review):
        study.save(root/'receipt.json', receipt)
        review['binding_sha256'] = machine.sha(root/'receipt.json')

    def test_cached_candidate_or_aliased_target_cannot_enter_measurement(self):
        for mutation in ('fresh', 'target'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                receipt, review = self.payload(root)
                if mutation == 'fresh':
                    receipt['build_anchors']['candidate']['first_party_artifacts'][0]['fresh'] = True
                else:
                    receipt['build_anchors']['candidate']['target_root'] = receipt['build_anchors']['baseline']['target_root']
                self.seal(root, receipt, review)
                with self.assertRaisesRegex(ValueError, 'reused|distinct'):
                    study.verified_payload(root, review)

    def test_post_review_elf_mutation_is_rejected_before_execution(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            receipt, review = self.payload(root)
            self.seal(root, receipt, review)
            path = root/'candidate/server'
            path.write_bytes(path.read_bytes()[:-1] + b'X')
            with self.assertRaisesRegex(ValueError, 'ELF identity mismatch'):
                study.verified_payload(root, review)

    def test_incomplete_code_review_and_failed_necessary_conditions_remain_hold(self):
        for mutation in ('decision', 'necessary', 'semantic'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                receipt, review = self.payload(root)
                if mutation == 'decision': review['decision'] = 'HOLD'
                if mutation == 'necessary': receipt['machine_gate']['necessary_conditions_passed'] = False
                if mutation == 'semantic': review['semantic_oracles']['candidate']['passed'] = False
                self.seal(root, receipt, review)
                with self.assertRaisesRegex(ValueError, 'HOLD'):
                    study.verified_payload(root, review)

    def symbols(self):
        frame = machine.frame_summary([dict(offset=0, text='push   %rbx'), dict(offset=1, text='sub    $0x20,%rsp'), dict(offset=5, text='ret')])
        item = dict(unresolved=False, address=0x100, instruction_count=3, frame=frame,
                    normalized=['synthetic'], calls=[dict(target=machine.SLOW)])
        roles = {r:{k:{s:copy.deepcopy(item) for s in machine.SYMBOLS} for k in ('server','commands-driver')} for r in ('baseline','candidate')}
        for role in roles.values():
            for binary in role.values(): binary['deadline_helper']['address'] = 0x200
        return roles

    def test_old_frame_or_caller_spill_growth_cannot_pass_necessary_gate(self):
        for mutation in ('frame', 'caller', 'helper'):
            with self.subTest(mutation=mutation):
                roles = self.symbols()
                candidate = roles['candidate']['server']
                if mutation == 'frame': candidate['memory_put']['frame']['max_rsp_reservation'] = 0x1e8
                if mutation == 'caller': candidate['database_memory_put']['frame']['prefix_stack_writes'] += 1
                if mutation == 'helper': candidate['deadline_helper']['address'] = candidate['memory_put']['address']
                gate = machine.necessary_conditions(roles, study.frozen()['machine_gate'])
                self.assertFalse(gate['necessary_conditions_passed'])
                self.assertFalse(gate['sufficient_for_measurement'])

    def test_shared_client_pin_saturation_is_not_service_headroom(self):
        row = dict(surface='tcp4', clients=4, seconds=1, phase='ab', cell_id='x', block=0, role='candidate',
                   resource_scopes={f'client-{i}':dict(cpu_total_ns=n) for i,n in enumerate((450000000,100000000,400000000,100000000))})
        result = study.headroom([row], dict(tcp_client_pins={'4':[2,3,2,3]}), .8)[0]
        self.assertTrue(result['service_improvement_interpretation_hold'])
        self.assertAlmostEqual(result['busy_fraction_by_pin'][2], .85)

    def test_original_aa_ineligible_cell_has_zero_ab_invocations(self):
        with tempfile.TemporaryDirectory() as raw:
            output = Path(raw)
            cell = study.cells(study.frozen())[0]
            state = SimpleNamespace(output=output, state={}, rows={}, topology={},
                plan={'cells':[cell], 'schedule':study.contracts.balanced_schedule([cell])}, plan_sha256='synthetic', remaining=lambda:60)
            harness = SimpleNamespace(run_cell=lambda *a: self.fail('AA-ineligible cell attempted AB'))
            with contextlib.redirect_stdout(io.StringIO()):
                reports = framework.Study.phase(state, 'ab', harness, eligible=set())
            self.assertEqual(reports[0]['observed_rows'], 0)
            self.assertFalse(reports[0]['aa_eligible'])

    def test_arm_elf_cannot_inherit_the_old_x86_frame_gate(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw)/'not-x86'
            path.write_bytes(b'\x7fELF\x02\x01' + bytes(10) + struct.pack('<HHIQQQIHHHHHH', 3, 183, 1, 0, 64, 64, 0, 64, 56, 0, 64, 0, 0))
            with self.assertRaisesRegex(ValueError, 'x86_64'):
                machine.ELF(path)

    def test_failure_storage_is_preserved_without_hashing_writers(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            storage = root/'storage'; storage.mkdir()
            with self.assertRaisesRegex(RuntimeError, 'writer state unknown'):
                with study.retaining_cell_directory(SimpleNamespace(storage=storage), root/'out', 'failure') as directory:
                    (directory/'state').write_text('preserve')
                    raise RuntimeError('writer state unknown')
            self.assertEqual((directory/'state').read_text(), 'preserve')
            self.assertFalse((root/'out/raw').exists())
            self.assertTrue((root/'out/retained-failures/failure.json').is_file())


if __name__ == '__main__':
    unittest.main()
