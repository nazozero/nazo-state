"""Pure plan/source/counterexample controls; no Rust, ELF, or child execution."""
import ast
import hashlib
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import common as c
import audit
import cpu
import panel
import qualification
import mixed_inputs


def source_function(path, name):
    text = Path(path).read_text()
    node = next(node for node in ast.parse(text).body if isinstance(node,ast.FunctionDef) and node.name == name)
    return ast.get_source_segment(text,node), node


class AdapterControls(unittest.TestCase):
    def test_exact_sparse_subset_preserves_original_order_and_pairing(self):
        c.config()
        p = c.protocol()
        keys = {tuple(case[key] for key in c.original.CASE_FIELDS) for case in c.inventory(p)}
        for phase in ('SMOKE','AA','AB'):
            original = c.original.smoke_plan(p) if phase == 'SMOKE' else c.original.plan(p, phase)
            expected = [row for row in original if tuple(row[key] for key in c.original.CASE_FIELDS) in keys]
            selected = c.schedule(p, phase)
            self.assertEqual(selected, expected)
            self.assertEqual(len(selected), 24 if phase == 'SMOKE' else 288)
            self.assertNotEqual([row['cell'] for row in selected], list(range(len(selected))))
        self.assertEqual({row['block'] for row in c.schedule(p,'AA')}, set(range(6)))

    def test_original_cell_body_validators_and_topology_are_unmodified(self):
        _, old = source_function(c.HERE/'original/lua_demand_panel.py','main')
        _, new = source_function(c.HERE/'panel.py','main')
        old_loop = next(node for node in ast.walk(old) if isinstance(node,ast.For) and isinstance(node.target,ast.Name) and node.target.id == 'cell')
        new_loop = next(node for node in ast.walk(new) if isinstance(node,ast.For) and isinstance(node.target,ast.Name) and node.target.id == 'cell')
        self.assertEqual(ast.dump(old_loop), ast.dump(new_loop))
        self.assertIs(panel.validate_result, c.original.validate_result)
        self.assertIs(audit.validate_result, c.original.validate_result)
        self.assertIs(audit.paired, c.original.paired)
        for name,pin in c.read(c.HERE/'provenance.json')['unchanged_topology_functions'].items():
            text, _ = source_function(c.HERE/'cpu.py',name)
            self.assertEqual(hashlib.sha256(text.encode()).hexdigest(), pin['sha256'])

    def test_overall_only_pass_and_smoke_cannot_authorize_ab(self):
        p = c.protocol()
        rows = c.schedule(p,'AA')
        values = []
        for row in rows:
            gates = p['families'][row['family']]['primary_AA_gates']
            parent_first = (row['role'] == 'parent') == (row['order'] == 0)
            metrics = {key:10 if row['role'] == 'parent' else 10*(1+(-2 if parent_first else 2)*tolerance)
                       for key,tolerance in gates.items()}
            values.append(dict(metrics=metrics))
        paired = c.original.paired(rows, values, p, 'AA', inventory=c.inventory(p))
        self.assertEqual(len(paired),12)
        self.assertTrue(all(item['complete'] for item in paired))
        self.assertTrue(all(gate['overall_passed'] for item in paired for gate in item['aa_metrics'].values()))
        self.assertTrue(all(item['aa_passed'] is False for item in paired))
        smoke = c.schedule(p,'SMOKE')
        incomplete = c.original.paired(smoke, [dict(metrics=dict(x=1)) for _ in smoke], p, 'AA', inventory=c.inventory(p))
        self.assertTrue(all(item['complete'] is False and item['aa_passed'] is False for item in incomplete))

    def test_hold_precedes_payload_or_product_access(self):
        with patch.object(mixed_inputs,'verified_payload',side_effect=AssertionError('payload accessed before qualification')) as payload:
            with self.assertRaisesRegex(ValueError,'D12 has not passed execution qualification'):
                qualification.qualify(Path('/not-a-payload'), Path('/not-an-origin'), Path('/not-a-review'))
            payload.assert_not_called()

    def test_resume_import_restores_shared_names_and_search_path(self):
        before = {name:sys.modules.get(name) for name in ('common','origin','verify')}
        paths = sys.path[:]
        loaded = c.load_resume()
        self.assertEqual(sys.path,paths)
        self.assertEqual({name:sys.modules.get(name) for name in before},before)
        self.assertIs(sys.modules['common'],c)
        self.assertIs(loaded.verify.c,loaded.common)
        self.assertIs(loaded.origin.c,loaded.common)
        self.assertEqual(Path(loaded.common.__file__).resolve(),c.RESUME/'common.py')
        self.assertEqual(c.canonical(loaded.common.inputs()),c.RESUME_INPUTS_SHA256)

    def test_old_v2_is_rejected_before_origin_body_access(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw)
            c.save(root/'build/receipt.json',dict(schema='pr158-typed-lifecycle-frozen-elf-v2'))
            with patch.object(mixed_inputs,'Origin',side_effect=AssertionError('origin accessed')) as origin:
                with self.assertRaisesRegex(ValueError,'mixed producer identity/scope differs'):
                    mixed_inputs.verified_payload(root,root/'origin',{})
                origin.assert_not_called()

    def test_replaced_origin_namespace_is_rejected(self):
        with tempfile.TemporaryDirectory() as raw:
            with self.assertRaisesRegex(ValueError,'input reference is missing or aliased'):
                mixed_inputs.Origin(Path(raw))

    def test_cache_relocation_preserves_historical_paths_and_rejects_cross_arm(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw)/'consumer-new/build'
            historical=Path('/producer-new/build')
            origin=Path('/producer-origin')
            compiler=dict(path='/producer-toolchain/rustc')
            provenance=c.read(c.STOCK/'cache-oracles/provenance.json')
            linked={name:dict(relocation=dict(actual_path=str(origin/'rlibs'/(name+'.rlib')),
                         retained=dict(sha256=name))) for name in c.stock.EXTERNS}
            view=dict(artifacts=[dict(filenames=[value['relocation']['actual_path'] for value in linked.values()])],
                linked_rlibs=linked,binaries=dict(server=dict(path=str(origin/'builds/baseline/bin/server'),sha256='P-server')),
                cache_oracles=dict(complete=True,provenance_sha256=c.digest(c.STOCK/'cache-oracles/provenance.json'),cases={}))
            for index,kind in enumerate(('embedded','tcp')):
                label='cache-'+kind+'-oracle'
                names=provenance['direct_externs'][kind]
                binary=dict(path=str(historical/'builds/baseline/bin'/label),source_path='/producer-work/'+label,
                            sha256=kind,linked_rlibs={name:name for name in names})
                argv=[compiler['path'],'--test',*c.stock.contracts.DRIVER_FLAGS,'--crate-name','pr158_cache_'+kind+'_oracle',
                      '-L','dependency='+str(origin/'rlibs')]
                argv += [value for name in names for value in ('--extern',name+'='+linked[name]['relocation']['actual_path'])]
                argv += ['/producer-checkout/tools/research/pr158_typed_lifecycle/cache-oracles/'+kind+'.rs','-o',binary['source_path']]
                binary['actual_command']=argv
                view['binaries'][label]=binary
                c.save(root/'commands'/f'{index:03}-baseline-{label}-link.json',dict(command=argv,cwd='/producer-checkout',
                       exit=0,timeout=False,quiescent=True))
                exact=provenance['exact_tests'][kind]
                case=dict(passed=True,exact=exact,elf_sha256=kind,server_sha256='P-server')
                for phase,key,args,text in [('list','listing',['--list','--format','terse'],exact+': test\n'),
                    ('exact','output',[exact,'--exact','--test-threads=1','--nocapture','--color','never'],
                     'test result: ok. 1 passed; 0 failed; 0 ignored;\n')]:
                    path=root/'commands'/f'{index:03}-baseline-{label}-{phase}.stdout'
                    path.parent.mkdir(parents=True,exist_ok=True)
                    path.write_text(text)
                    stdout=dict(path=str(path.relative_to(root)),bytes=path.stat().st_size,sha256=c.digest(path))
                    c.save(path.with_suffix('.json'),dict(command=[binary['path'],*args],exit=0,timeout=False,quiescent=True,
                           stdout=stdout,command_environment=dict(NAZO_SERVER_UNDER_TEST=view['binaries']['server']['path'],
                           NAZO_TEST_DATA_ROOT=str(historical/'oracle-data/baseline'/kind))))
                    case[key+'_path'],case[key+'_sha256']=stdout['path'],stdout['sha256']
                view['cache_oracles']['cases'][kind]=case
            mixed_inputs.check_baseline_cache(root,view,compiler,historical)
            view['cache_oracles']['cases']['tcp']['server_sha256']='N-server'
            with self.assertRaisesRegex(ValueError,'P cache case/ELF identity differs'):
                mixed_inputs.check_baseline_cache(root,view,compiler,historical)


if __name__ == '__main__':
    unittest.main()
