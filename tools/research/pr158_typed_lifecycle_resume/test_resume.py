"""Synthetic controller controls only; no compiler, product, or download."""
import ast
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import common as c
from build import ResumeBuild
import ordinary
import verify


def package_fixture(version='4.2.1'):
    actual = dict(id='path+file:///frozen/service#'+version,name='nazo-state-server',version=version,
                  manifest_path='/frozen/service/Cargo.toml')
    metadata = dict(packages=[dict(id='registry-wrong',name='nazo-state-server',version='999',manifest_path='/registry/Cargo.toml'),actual],
                    workspace_members=[actual['id']])
    manifest = dict(artifacts=[dict(target=dict(name='nazo_state_server',kind=['lib']),package_id=actual['id'])])
    return metadata,manifest,actual


class Controls(unittest.TestCase):
    def test_actual_service_package_id_selects_version(self):
        metadata,manifest,actual = package_fixture()
        self.assertEqual(c.service_version(metadata,manifest),actual)
        metadata['workspace_members'] = []
        with self.assertRaisesRegex(ValueError,'package version does not identify'):
            c.service_version(metadata,manifest)

    def test_missing_macro_failure_is_fixed_by_explicit_metadata_environment(self):
        metadata,manifest,package = package_fixture('7.3.2')
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            builder = object.__new__(ResumeBuild)
            builder.output,builder.work,builder.compiler = root/'out',root/'work','/synthetic/rustc'
            builder.env = {'PATH':'/synthetic'}
            selected = {name:'/origin/lib'+name+'.rlib' for name in c.stock.EXTERNS}
            builder.manifests = dict(baseline=dict(artifacts=[dict(filenames=list(selected.values()))],
                linked_rlibs={name:dict(sha256=name) for name in c.stock.EXTERNS},binaries={}))
            builder.runtime_inputs = lambda role,names:selected
            builder.version = lambda role:(c.service_version(metadata,manifest),dict(scope='origin',path='metadata'))
            calls = []
            builder.command = lambda label,argv,**kwargs:calls.append((label,argv,kwargs))
            builder.retain_binary = lambda *args,**kwargs:dict(sha256='synthetic')
            builder.link_demand_driver('baseline')
            self.assertEqual(calls[0][2]['env'],{'PATH':'/synthetic','CARGO_PKG_VERSION':'7.3.2'})
            self.assertEqual(builder.env,{'PATH':'/synthetic'})
            self.assertEqual(builder.manifests['baseline']['binaries']['demand-driver']['package_version']['package'],package)

    def test_baseline_product_rebuild_has_no_parent_build_call(self):
        with patch.object(c.stock.Build,'build',side_effect=AssertionError('would compile product')) as build:
            with self.assertRaisesRegex(ValueError,'P product must never be rebuilt'):
                object.__new__(ResumeBuild).build('baseline')
            build.assert_not_called()

    def test_current_parent_probe_matches_inherited_candidate_affinity_and_timeout(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw)
            builder=object.__new__(ResumeBuild)
            builder.output=root/'new'
            builder.output.mkdir()
            probe=builder.output/'probe.stdout'
            probe.write_text('256\n')
            old={key:'synthetic' for key in ('source','profile','rustc','cargo','driver_source_sha256')}
            old.update(cargo_config=[],native_shards=256)
            selected={name:dict(actual_path='/origin/'+name+'.rlib',old_path='/historical/'+name+'.rlib',
                retained=dict(scope='origin',path=name+'.rlib',bytes=1,sha256=name)) for name in c.stock.EXTERNS}
            builder.origin=SimpleNamespace(manifest=old,root=root/'origin',proof=lambda:{},
                selected=lambda names:{name:selected[name] for name in names},binaries={kind:dict(scope='origin',path=kind,bytes=1,sha256=kind)
                    for kind in ('server','native-driver','commands-driver')})
            builder.topology=dict(server_cpus=[0,1])
            builder.manifests={}
            calls=[]
            builder.command=lambda label,argv,**kwargs:(calls.append((label,argv,kwargs)) or probe)
            builder.link_demand_driver=lambda role:None
            builder.cache_oracles=lambda role:None
            builder.shared_wire=lambda:None
            builder.baseline_view()
            self.assertEqual(calls[0][2],dict(timeout=30,cpus=[0,1]))
            self.assertEqual(builder.manifests['baseline']['historical_native_shards'],256)
            self.assertEqual(builder.manifests['baseline']['native_shards'],256)

    def test_old_v2_cannot_masquerade_as_mixed_source(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw)
            c.save(root/'receipt.json',dict(schema='pr158-typed-lifecycle-frozen-elf-v2'))
            c.save(root/'review.json',{})
            with patch.object(c,'approve',return_value=c.config()),patch.object(verify,'Origin',side_effect=AssertionError('origin accessed')) as origin:
                with self.assertRaisesRegex(ValueError,'mixed producer identity/scope differs'):
                    verify.verified_payload(root,root/'origin',root/'review.json')
                origin.assert_not_called()

    def test_ordinary_measurement_body_is_identical_after_input_gate(self):
        def function(path,name):
            text=Path(path).read_text()
            node=next(node for node in ast.parse(text).body if isinstance(node,ast.FunctionDef) and node.name==name)
            return ast.get_source_segment(text,node)
        old=function(c.STOCK/'study.py','measure_child')
        new=function(c.HERE/'ordinary.py','measure_child')
        marker="    aa = framework.Study.phase(study, 'aa', measurement)"
        self.assertEqual(old[old.index(marker):],new[new.index(marker):])
        self.assertIs(ordinary.cells,c.stock.cells)
        self.assertEqual(len(ordinary.cells()),15)


if __name__ == '__main__':
    unittest.main()
