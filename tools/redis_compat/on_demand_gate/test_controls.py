import json
import unittest

from run import (CHECK, EXACTS, FEATURES, HELPER, MARKER, OBSERVATION, RECOVERY_EXACT,
                 RECOVERY_OBSERVATION, RESOURCE, STOP_EXACT,
                 marker_lines, parse_cargo_output, source_boundary, validate_codegen,
                 validate_exact, validate_negative, validate_observation, validate_profile,
                 validate_recovery, without_stopped_check)


def terminal(success=True):
    return json.dumps({'reason': 'build-finished', 'success': success})


def exact_output(exact=STOP_EXACT, passed=True, observation=False):
    result = 'ok' if passed else 'FAILED'
    summary = 'ok. 1 passed; 0 failed;' if passed else 'FAILED. 0 passed; 1 failed;'
    extra = ('on-demand-stopped-observation ' + json.dumps(OBSERVATION) + '\n') if observation else ''
    return (f'running 1 test\ntest {exact} ... {result}\n{extra}\n'
            f'test result: {summary} 0 ignored; 0 measured; 100 filtered out; finished in 0.00s\n')


def negative_output():
    return exact_output(passed=False) + (
        f"\nthread '{STOP_EXACT}' (123) panicked at {RESOURCE}:42:5:\n{MARKER}\n")


def compiler():
    return ['rustc', '-C', 'opt-level=3', '-Clto=thin', '-C', 'codegen-units=1', '-Cdebuginfo=1'] + [
        word for name in FEATURES for word in ('--cfg', 'feature="' + name + '"')]


class CargoControls(unittest.TestCase):
    def test_streamed_verbose_build_scripts_and_json_are_preserved(self):
        messages = iter(['[libc 0.2.191] cargo:rerun-if-changed=build.rs\n', '\n',
            '  {"reason":"compiler-artifact","target":{"name":"x"}}\n', terminal() + '\n'])
        artifacts, counts = parse_cargo_output(messages)
        self.assertEqual(artifacts, [{'reason': 'compiler-artifact', 'target': {'name': 'x'}}])
        self.assertEqual(counts['prefixed_build_script_lines'], 1)
        self.assertEqual(counts['blank_lines'], 1)
        self.assertEqual(counts['JSON_messages'], 2)

    def test_unknown_stdout_is_not_silently_dropped(self):
        for bad in ('unrecognized text', '[not-a-build-script]', '[1,2]', '{broken', '{}'):
            with self.subTest(line=bad), self.assertRaises(ValueError):
                parse_cargo_output([bad, terminal()])

    def test_successful_unique_terminal_is_required(self):
        for lines in ([], [terminal(False)], [terminal(), terminal()],
                      [terminal(), '{"reason":"compiler-artifact"}']):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                parse_cargo_output(lines)

    def test_native_profile_and_actual_compiler_features(self):
        validate_profile({'opt_level': '3', 'debuginfo': 1, 'debug_assertions': False, 'overflow_checks': False})
        self.assertEqual(validate_codegen(compiler())['features'], FEATURES)

    def test_old_research_codegen_does_not_count_as_native_release(self):
        for old, new in (('-Clto=thin', '-Clto=off'), ('codegen-units=1', 'codegen-units=128'),
                         ('-Cdebuginfo=1', '-Cdebuginfo=0'), ('opt-level=3', 'opt-level=0')):
            words = [new if value == old else value for value in compiler()]
            with self.subTest(flag=new), self.assertRaises(ValueError):
                validate_codegen(words)

    def test_duplicate_or_missing_features_and_codegen_are_rejected(self):
        for words in (compiler()[:-2], compiler() + ['-Clto=thin'],
                      compiler() + ['--cfg', 'feature="lua"'], compiler() + ['-C']):
            with self.subTest(words=words[-2:]), self.assertRaises(ValueError):
                validate_codegen(words)


class ExactControls(unittest.TestCase):
    def test_all_eleven_names_are_distinct_and_both_lifecycle_gates_are_named(self):
        self.assertEqual(len(set(EXACTS)), 11)
        self.assertEqual(EXACTS.count(STOP_EXACT), 1)
        self.assertEqual(EXACTS.count(RECOVERY_EXACT), 1)

    def test_one_named_positive_and_actual_resource_observation(self):
        stdout = exact_output(observation=True)
        validate_exact(stdout, STOP_EXACT)
        self.assertEqual(validate_observation(stdout), OBSERVATION)

    def test_zero_wrong_ignored_duplicate_exacts_are_rejected(self):
        stdout = exact_output()
        for bad in (stdout.replace('running 1 test', 'running 0 tests'),
                    stdout.replace(STOP_EXACT, 'other::exact'),
                    stdout.replace(' ... ok', ' ... ignored'), stdout + stdout):
            with self.subTest(stdout=bad[:50]), self.assertRaises(ValueError):
                validate_exact(bad, STOP_EXACT)

    def test_missing_duplicate_and_wrong_resource_namespace_are_rejected(self):
        stdout = exact_output(observation=True)
        for bad in (exact_output(), stdout + stdout,
                    stdout.replace('"lua_views_entered": 0', '"lua_views_entered": 1'),
                    stdout.replace('"shutdown_views_entered": 1', '"shutdown_views_entered": 0'),
                    stdout.replace('"spawn_attempts": 0', '"spawn_attempts": false'),
                    stdout.replace('"dispatch_rejected": true', '"dispatch_rejected": 1')):
            with self.subTest(stdout=bad[:50]), self.assertRaises(ValueError):
                validate_observation(bad)

    def test_actual_failed_shutdown_and_first_lua_recovery_observation(self):
        stdout = exact_output(exact=RECOVERY_EXACT) + (
            'on-demand-shutdown-failure-observation ' + json.dumps(RECOVERY_OBSERVATION) + '\n')
        validate_exact(stdout, RECOVERY_EXACT)
        self.assertEqual(validate_recovery(stdout), RECOVERY_OBSERVATION)

    def test_recovery_cannot_mean_stopped_or_no_real_first_lua(self):
        stdout = 'on-demand-shutdown-failure-observation ' + json.dumps(RECOVERY_OBSERVATION) + '\n'
        for bad in (stdout.replace('"shutdown_stopped": false', '"shutdown_stopped": true'),
                    stdout.replace('"lua_views_entered": 1', '"lua_views_entered": 0'),
                    stdout.replace('"failure_reply_verified": true', '"failure_reply_verified": false'),
                    stdout.replace('"spawn_attempts": 1', '"spawn_attempts": 2')):
            with self.subTest(stdout=bad[:50]), self.assertRaises(ValueError):
                validate_recovery(bad)


class NegativeControls(unittest.TestCase):
    def test_one_actual_marker_failure_is_required(self):
        verdict = validate_negative(negative_output(), '', 101, False, [42, 43, 44])
        self.assertTrue(verdict['expected_failure'])

    def test_timeout_signal_and_non_libtest_exit_are_not_negative_success(self):
        for code, timed_out in ((101, True), (-6, False), (1, False), (0, False)):
            with self.subTest(code=code, timed_out=timed_out), self.assertRaises(ValueError):
                validate_negative(negative_output(), '', code, timed_out, [42])

    def test_zero_tests_wrong_assertion_and_missing_marker_are_rejected(self):
        stdout = negative_output()
        for bad in (stdout.replace('running 1 test', 'running 0 tests'),
                    stdout.replace(MARKER, 'some other panic'),
                    stdout.replace(':42:5:', ':41:5:'),
                    stdout.replace(RESOURCE, 'other.rs'),
                    stdout.replace(STOP_EXACT, 'other::exact')):
            with self.subTest(stdout=bad[-100:]), self.assertRaises(ValueError):
                validate_negative(bad, '', 101, False, [42])

    def test_duplicate_marker_other_thread_panic_and_pass_observation_are_rejected(self):
        stdout = negative_output()
        for extra in ('\n' + MARKER, "\nthread 'worker' panicked at other.rs:1:1:\nboom\n",
                      '\non-demand-stopped-observation {}\n'):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                validate_negative(stdout + extra, '', 101, False, [42])

    def test_success_or_unrelated_failure_cannot_replace_the_named_negative(self):
        for stdout in (exact_output(), negative_output().replace(' ... FAILED', ' ... ignored')):
            with self.subTest(stdout=stdout[:50]), self.assertRaises(ValueError):
                validate_negative(stdout, '', 101, False, [42])


class SourceControls(unittest.TestCase):
    def test_negative_changes_only_the_existing_terminal_permission_check(self):
        before = '// kept before\n' + HELPER + '// kept after\n'
        after = without_stopped_check(before)
        self.assertEqual(after, before.replace(CHECK, ''))
        self.assertIn('let _active = self.active.lock().unwrap();', after)
        self.assertIn('        start()', after)
        self.assertEqual(len(before) - len(after), len(CHECK))

    def test_missing_modified_or_duplicate_helper_is_rejected(self):
        for source in ('', HELPER.replace('self.stopped()', 'false'), HELPER + HELPER,
                       HELPER.replace('        start()', '        changed()')):
            with self.subTest(source=source[:40]), self.assertRaises(ValueError):
                without_stopped_check(source)

    def test_marker_is_bound_to_the_actual_dispatch_assertion(self):
        source = 'fn test() {\n    assert!(\n        dispatched.is_err(),\n        "' + MARKER + '"\n    );\n}\n'
        self.assertEqual(marker_lines(source), [2, 3, 4, 5])
        with self.assertRaises(ValueError):
            marker_lines(source.replace('dispatched.is_err(),', 'true,'))
        with self.assertRaises(ValueError):
            marker_lines(source + source)

    def test_shared_mutex_source_boundary_preserves_the_hot_sender_return(self):
        work = ('    fn sender_for(&self) {\n'
            '        if let Some(sender) = self.sender.get() {\n'
            '            return Ok(sender);\n        }\n'
            '        shared.shutdown.with_start(|| { real(); })\n    }\n'
            '    pub(crate) fn dispatch() {}\n')
        shutdown = HELPER + ('    fn finish() {\n'
            '        let mut active = self.active.lock().unwrap();\n'
            '        self.stopped.store(true, Ordering::Release);\n    }\n'
            '\npub(crate) fn bind() {}\n')
        self.assertIn('Shared-mutex source proof only', source_boundary(work, shutdown)['concurrent_scope'])
        with self.assertRaises(ValueError):
            source_boundary(work, shutdown.replace('        self.stopped.store', '        drop(active);\n        self.stopped.store'))
        with self.assertRaises(ValueError):
            source_boundary(work.replace('shared.shutdown.with_start', 'other'), shutdown)


if __name__ == '__main__':
    unittest.main()
