import json
import unittest

from run import EXACT, codegen, parse_cargo_output, validate_exact
from source_boundary import erase


def observation():
    return [
        {'event': 'claim', 'attempt': 1, 'busy': False},
        {'event': 'dispatched', 'slot': 2, 'pending': 1},
        {'event': 'worker_before', 'task': 1, 'slot': 2},
        {'event': 'claim', 'attempt': 2, 'busy': True},
        {'event': 'published', 'slot': 2, 'busy': False},
        {'event': 'worker_before', 'task': 2, 'slot': 3},
        {'event': 'dispatched', 'slot': 3, 'pending': 2},
        {'event': 'published', 'slot': 3, 'busy': False},
        {'event': 'taken', 'pending': 2, 'slots': [2, 3]},
        {'event': 'consumed', 'slot': 2, 'pending': 1},
        {'event': 'consumed', 'slot': 3, 'pending': 0},
        {'event': 'drained', 'pending': 0, 'occupied': [2, 3], 'free': []},
    ]


def stdout(trace=None):
    return ('running 1 test\ntest ' + EXACT + ' ... ok\n\nsuccesses:\n\n---- ' + EXACT + ' stdout ----\n'
        + 'completion-owner-observation ' + json.dumps(observation() if trace is None else trace)
        + '\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 850 filtered out; finished in 0.00s\n')


class ExactControls(unittest.TestCase):
    def test_actual_show_output_shape(self):
        self.assertEqual(validate_exact(stdout()), observation())

    def test_zero_tests_does_not_pass(self):
        with self.assertRaises(ValueError):
            validate_exact(stdout().replace('running 1 test', 'running 0 tests'))

    def test_wrong_exact_does_not_pass(self):
        with self.assertRaises(ValueError):
            validate_exact(stdout().replace('test ' + EXACT + ' ...', 'test unrelated ...'))

    def test_ignored_exact_does_not_pass(self):
        with self.assertRaises(ValueError):
            validate_exact(stdout().replace(' ... ok', ' ... ignored'))

    def test_duplicate_transcript_does_not_pass(self):
        with self.assertRaises(ValueError):
            validate_exact(stdout() + 'completion-owner-observation ' + json.dumps(observation()) + '\n')

    def test_public_concurrency_without_actual_batch_is_rejected(self):
        trace = observation()
        trace[8]['slots'] = [2]
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_duplicate_peer_slot_is_rejected(self):
        trace = observation()
        trace[6]['slot'] = 2
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_missing_second_decrement_is_rejected(self):
        trace = observation()
        trace[10]['pending'] = 1
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_occupied_slot_in_free_list_is_rejected(self):
        trace = observation()
        trace[-1]['free'] = [2]
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_second_claim_without_busy_owner_is_rejected(self):
        trace = observation()
        trace[3]['busy'] = False
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_publish_without_claim_release_is_rejected(self):
        trace = observation()
        trace[7]['busy'] = True
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_worker_did_not_receive_second_slot_is_rejected(self):
        trace = observation()
        trace[5]['slot'] = 2
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_gate_failure_cannot_replace_real_observation(self):
        trace = observation()
        trace[5] = {'event': 'gate_failed', 'gate': 'first-worker', 'reason': 'timeout'}
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_first_publish_before_second_claim_is_rejected(self):
        trace = observation()
        trace[3], trace[4] = trace[4], trace[3]
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))

    def test_take_before_second_publish_is_rejected(self):
        trace = observation()
        trace[7], trace[8] = trace[8], trace[7]
        with self.assertRaises(ValueError):
            validate_exact(stdout(trace))


class SourceControls(unittest.TestCase):
    def test_guarded_statement_is_erased(self):
        stripped, nodes = erase('fn f() {\n    #[cfg(test)]\n    let p = active();\n    real();\n}\n')
        self.assertEqual((stripped, nodes), ('fn f() {\n    real();\n}\n', 1))

    def test_nested_braces_and_literals_do_not_end_the_node(self):
        stripped, nodes = erase('fn f() {\n    #[cfg(test)]\n    if ready { nested("}"); if p { run(); } }\n    real();\n}\n')
        self.assertEqual((stripped, nodes), ('fn f() {\n    real();\n}\n', 1))

    def test_path_attribute_is_attached_to_test_module(self):
        stripped, nodes = erase('#[cfg(test)]\n#[path = "owner_tests.rs"]\npub(crate) mod owner_tests;\nreal();\n')
        self.assertEqual((stripped, nodes), ('real();\n', 1))

    def test_comment_markers_are_not_test_nodes(self):
        source = '/*\n#[cfg(test)]\nlet p = active();\n*/\nreal();\n'
        self.assertEqual(erase(source), (source, 0))

    def test_raw_string_markers_are_not_test_nodes(self):
        source = 'let s = r#"\n#[cfg(test)]\nlet p = active();\n"#;\nreal();\n'
        self.assertEqual(erase(source), (source, 0))

    def test_unsupported_else_is_rejected(self):
        with self.assertRaises(ValueError):
            erase('#[cfg(test)]\nif ready { run(); } else { other(); }\n')

    def test_unguarded_real_change_is_preserved(self):
        before = 'fn f() {\n    real();\n}\n'
        changed = 'fn f() {\n    #[cfg(test)]\n    let p = active();\n    wrong();\n}\n'
        self.assertNotEqual(erase(before)[0], erase(changed)[0])

    def test_unbalanced_source_is_rejected(self):
        with self.assertRaises(ValueError):
            erase('#[cfg(test)]\nif ready { run();\n')

    def test_codegen_forms_preserve_actual_flags(self):
        flags, features = codegen(['rustc', '-C', 'opt-level=3', '-Clto=off', '-Ccodegen-units=128', '--cfg', 'feature="default"'])
        self.assertEqual(flags, {'opt-level': '3', 'lto': 'off', 'codegen-units': '128'})
        self.assertEqual(features, ['default'])


class CargoOutputControls(unittest.TestCase):
    def test_real_verbose_build_script_prefix_is_classified(self):
        source = '[quote 1.0.47] cargo:rerun-if-changed=build.rs\n' + json.dumps({'reason': 'compiler-artifact', 'target': {'name': 'example'}}) + '\n' + json.dumps({'reason': 'build-finished', 'success': True}) + '\n'
        artifacts, receipt = parse_cargo_output(source)
        self.assertEqual(artifacts, [{'reason': 'compiler-artifact', 'target': {'name': 'example'}}])
        self.assertEqual(receipt['prefixed_build_script_lines'], 1)
        self.assertEqual(receipt['JSON_messages'], 2)

    def test_malformed_JSON_is_not_discarded(self):
        with self.assertRaises(json.JSONDecodeError):
            parse_cargo_output('{"reason": broken}\n{"reason":"build-finished","success":true}\n')

    def test_indented_malformed_JSON_is_not_discarded(self):
        with self.assertRaises(json.JSONDecodeError):
            parse_cargo_output(' {"reason": broken}\n{"reason":"build-finished","success":true}\n')

    def test_unrecognized_non_JSON_is_not_discarded(self):
        with self.assertRaises(ValueError):
            parse_cargo_output('truncated compiler output\n{"reason":"build-finished","success":true}\n')

    def test_missing_build_finished_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_cargo_output('[quote 1.0.47] cargo:rerun-if-changed=build.rs\n')

    def test_failed_build_finished_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_cargo_output('{"reason":"build-finished","success":false}\n')

    def test_duplicate_build_finished_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_cargo_output('{"reason":"build-finished","success":true}\n' * 2)

    def test_nonterminal_build_finished_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_cargo_output('{"reason":"build-finished","success":true}\n{"reason":"compiler-artifact"}\n')


if __name__ == '__main__':
    unittest.main()
