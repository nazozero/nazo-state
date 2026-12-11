"""Synthetic parser/contract checks; these never compile or run Rust."""
import copy
import unittest
from pathlib import Path
from types import SimpleNamespace
import gate


class GateControls(unittest.TestCase):
    def test_only_the_frozen_common_encoder_type_correction_is_accepted(self):
        path = gate.ORACLES[0]
        root = Path(__file__).resolve().parents[3]
        content = (root/path).read_bytes()
        original = gate.original_assertion_bytes(path, content)
        self.assertEqual(gate.sha(original), gate.ORIGINAL_ASSERTIONS[path]['sha256'])
        self.assertEqual(len(content), len(original)+1)
        for changed in [content+b'\n', original, content.replace(b'Some(3)', b'Some(4)', 1)]:
            with self.assertRaises(ValueError):
                gate.original_assertion_bytes(path, changed)

    def test_a_filter_or_ignored_test_is_not_a_pass(self):
        self.assertTrue(gate.test_passed('running 1 test\ntest owner::case ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 9 filtered out;\n','owner::case'))
        for output in [
            'running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored;',
            'running 1 test\ntest owner::case ... ignored\ntest result: ok. 0 passed; 0 failed; 1 ignored;',
            'running 1 test\ntest other::case ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;',
            'running 1 test\ntest owner::case ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;',
        ]:
            self.assertFalse(gate.test_passed(output,'owner::case'))

    def test_actual_unwind_output_can_still_pass_one_exact_test(self):
        self.assertTrue(gate.test_passed('running 1 test\ntest owner::unwind ... an intentional callback message\nok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n','owner::unwind'))

    def test_release_compiler_flags_are_read_as_flags(self):
        words,flags=gate.compiler_flags('Running `/real/rustc --crate-name nazo_state_server --test -C opt-level=3 -C debuginfo=1 -C codegen-units=1 -C lto=thin src/lib.rs`')
        self.assertIn('--test',words);self.assertEqual(flags['codegen-units'],'1');self.assertEqual(flags['lto'],'thin')

    def test_partial_or_moving_source_names_are_rejected(self):
        for value in ['main','073d79de','A'*40,'g'*40]:
            with self.assertRaises(ValueError):gate.full_sha(value)
        self.assertEqual(gate.full_sha(gate.BASE),gate.BASE)

    def test_remote_freeze_requires_ready_commits_trees_and_common_profile(self):
        frozen={'schema':'pr158-observed-owner-pair-v1','status':'ready','profile':'test',
                **{role:{'sha':str(i)*40,'tree':str(i+3)*40} for i,role in enumerate(('base','parent','candidate'),1)}}
        self.assertEqual(gate.frozen_shape(frozen),frozen)
        for change in [{'status':'not-frozen'},{'profile':'service-cgu128'},{'parent':{'sha':'local-branch','tree':'a'*40}}]:
            with self.assertRaises(ValueError):gate.frozen_shape(dict(frozen,**change))

    def test_output_work_and_repository_must_not_overlap(self):
        repo=Path('/tmp/pr158-gate-controls/repository')
        for output,work in [(repo/'out',repo.parent/'work'),(repo.parent/'out',repo.parent/'out'/'work'),(repo.parent,repo.parent/'work')]:
            args=SimpleNamespace(repo=repo,output=output,work=work)
            with self.assertRaises(ValueError):gate.Gate(args,{})

    def fixture(self):
        features={'core':['fixed-clock','key-watch','persistence'],'server':[]}
        plan={'sources':{'parent':{'features':features}},'profile':'test','configuration':'minimal',
              'required_tests':{'nazo_state_server':['owner'],**gate.INTEGRATION}}
        profile={'opt_level':'0','debuginfo':2,'debug_assertions':True,'overflow_checks':True,'test':False}
        messages=[]
        for name,which in [('nazo_state','core'),('nazo_state_server','server')]:
            messages.append({'reason':'compiler-artifact','target':{'name':name},'profile':dict(profile),'features':features[which],'fresh':False,'executable':None})
        for name in plan['required_tests']:
            messages.append({'reason':'compiler-artifact','target':{'name':name},'profile':dict(profile,test=True),'features':features['server'],'fresh':False,'executable':'/tmp/'+name})
        messages.append({'reason':'build-finished','success':True})
        return plan,messages

    def test_complete_actual_feature_closure_is_required(self):
        plan,messages=self.fixture()
        artifacts,executables=gate.verify_artifacts(messages,plan,'parent')
        self.assertEqual(set(executables),set(plan['required_tests']))
        bad=copy.deepcopy(messages);bad[0]['features']=['fixed-clock']
        with self.assertRaises(RuntimeError):gate.verify_artifacts(bad,plan,'parent')
        bad=copy.deepcopy(messages);bad[3]['features']=['lua']
        with self.assertRaises(RuntimeError):gate.verify_artifacts(bad,plan,'parent')

    def test_no_lua_build_cannot_hide_a_compiled_lua_dependency(self):
        plan,messages=self.fixture()
        messages.insert(0,{'reason':'compiler-artifact','target':{'name':'lua_vm'},'profile':{},'features':[],'fresh':False,'executable':None})
        with self.assertRaises(RuntimeError):gate.verify_artifacts(messages,plan,'parent')

    def test_missing_binary_or_profile_drift_is_not_accepted(self):
        plan,messages=self.fixture()
        bad=copy.deepcopy(messages);bad.pop(2)
        with self.assertRaises(RuntimeError):gate.verify_artifacts(bad,plan,'parent')
        bad=copy.deepcopy(messages);bad[0]['profile']['opt_level']='3'
        with self.assertRaises(RuntimeError):gate.verify_artifacts(bad,plan,'parent')
        bad=copy.deepcopy(messages);bad[0]['fresh']=True
        with self.assertRaises(RuntimeError):gate.verify_artifacts(bad,plan,'parent')

if __name__=='__main__':unittest.main()
