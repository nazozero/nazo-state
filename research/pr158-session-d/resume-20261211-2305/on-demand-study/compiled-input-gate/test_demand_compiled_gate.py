"""Pure Python controls; no original large artifact or product process is needed."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import demand_compiled_gate as gate
from demand_source import InvalidEvidence


class CompiledGateControls(unittest.TestCase):
    def directory(self, root, files):
        for name, raw in files.items():
            path = root / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
        return gate.OriginalEvidence(directory=root)

    def test_complete_actual_body_hash_and_magic_both_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bodies = {'parent/server': b'\x7fELF actual body', 'parent/runtime-libraries/x.rlib': b'!<arch>\nactual library'}
            evidence = self.directory(root, bodies)
            for name, raw in bodies.items():
                expected = {'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}
                kind = 'elf' if name.endswith('server') else 'rlib'
                proof = evidence.body(name, expected, kind)
                self.assertTrue(proof['magic_checked'] and proof['body_rehashed'])
                with self.assertRaises(InvalidEvidence):
                    evidence.body(name, {**expected, 'sha256': '0' * 64}, kind)

    def test_wrong_format_with_matching_hash_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            evidence = self.directory(Path(tmp), {'server': b'not an ELF'})
            with self.assertRaises(InvalidEvidence):
                evidence.body('server', evidence.identity('server'), 'elf')
            with self.assertRaises(InvalidEvidence):
                evidence.body('server', evidence.identity('server'), 'rlib')

    def test_archive_whole_hash_and_selected_member_body_are_both_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'original.zip'
            with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
                archive.writestr(gate.PREFIX + 'parent/server', b'\x7fELF fixture')
                archive.writestr('demand-preflight/retained.log', b'original failure')
            original = gate.file_identity(path)
            with patch.object(gate, 'ARCHIVE_BYTES', original['bytes']), patch.object(gate, 'ARCHIVE_SHA256', original['sha256']):
                evidence = gate.OriginalEvidence(archive=path)
                try:
                    self.assertEqual(evidence.raw('parent/server'), b'\x7fELF fixture')
                    self.assertEqual(evidence.archive_identity, original)
                    self.assertNotIn('demand-preflight/retained.log', evidence.members)
                finally:
                    evidence.close()
            with self.assertRaises(InvalidEvidence):
                gate.OriginalEvidence(archive=path)

    def test_archive_traversal_is_rejected_before_member_use(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'bad.zip'
            with zipfile.ZipFile(path, 'w') as archive:
                archive.writestr('../escape', b'bad')
            original = gate.file_identity(path)
            with patch.object(gate, 'ARCHIVE_BYTES', original['bytes']), patch.object(gate, 'ARCHIVE_SHA256', original['sha256']):
                with self.assertRaises(InvalidEvidence):
                    gate.OriginalEvidence(archive=path)

    def test_directory_symlinks_and_escaping_refs_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); (root / 'raw').write_bytes(b'original')
            evidence = gate.OriginalEvidence(directory=root)
            for name in ['../raw', '/raw', './raw', 'a\\raw']:
                with self.assertRaises(InvalidEvidence):
                    evidence.raw(name)
            (root / 'link').symlink_to(root / 'raw')
            with self.assertRaises(InvalidEvidence):
                gate.OriginalEvidence(directory=root)

    def test_read_bound_fails_explicitly_without_truncating_original(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); raw = b'original bytes'
            evidence = self.directory(root, {'raw': raw})
            with patch.object(gate, 'MAX_READ', 3), self.assertRaises(InvalidEvidence):
                evidence.raw('raw')
            self.assertEqual((root / 'raw').read_bytes(), raw)

    def exact(self, name='module::exact', listed=3):
        listing = b'module::exact: test\n' + b''.join(f'other::{n}: test\n'.encode() for n in range(listed - 1))
        output = (f'\nrunning 1 test\ntest {name} ... ok\n\n'
            f'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; {listed-1} filtered out; finished in 0.10s\n').encode()
        return output, listing

    def test_actual_named_exact_and_listing_are_parsed(self):
        output, listing = self.exact()
        proof = gate.exact_stdout(output, 'module::exact', listing)
        self.assertEqual(proof['passed'], 1)
        self.assertEqual(proof['listed_tests'], 3)
        self.assertEqual(proof['stdout_sha256'], hashlib.sha256(output).hexdigest())

    def test_zero_ignored_wrong_named_and_wrong_filtered_public_tests_fail(self):
        output, listing = self.exact()
        alternatives = [output.replace(b'running 1 test', b'running 0 tests'),
            output.replace(b'module::exact ... ok', b'module::wrong ... ok'),
            output.replace(b'... ok', b'... ignored'), output.replace(b'2 filtered out', b'0 filtered out'),
            output.replace(b'1 passed; 0 failed', b'0 passed; 1 failed'), output + b'thread x panicked at invalid\n']
        for changed in alternatives:
            with self.subTest(tail=changed[-90:]), self.assertRaises(InvalidEvidence):
                gate.exact_stdout(changed, 'module::exact', listing)

    def test_duplicate_listing_named_pass_or_summary_is_rejected(self):
        output, listing = self.exact()
        for changed_output, changed_listing in [(output, listing + b'module::exact: test\n'),
            (output + b'test module::exact ... ok\n', listing),
            (output + output, listing)]:
            with self.assertRaises(InvalidEvidence):
                gate.exact_stdout(changed_output, 'module::exact', changed_listing)

    def artifact(self, name='fixture', filename='/target/libfixture-a.rlib', test=False):
        return {'package_id': 'path+file:///source/' + name + '#1.0',
            'target': {'name': name, 'kind': ['lib'], 'crate_types': ['lib']},
            'filenames': [filename], 'profile': {'opt_level': '3', 'debuginfo': 1,
                'debug_assertions': False, 'overflow_checks': False, 'test': test},
            'features': ['lua'], 'fresh': False}

    def test_library_selection_uses_exact_actual_output_path(self):
        a = self.artifact(); b = self.artifact(filename='/target/libfixture-b.rlib')
        self.assertEqual(gate.library_row([a, b], 'fixture', '/target/libfixture-a.rlib')[0], a)
        for rows, path in [([a, b], None), ([b], '/target/libfixture-a.rlib'), ([a, copy.deepcopy(a)], None)]:
            with self.assertRaises(InvalidEvidence):
                gate.library_row(rows, 'fixture', path)

    def test_runtime_profile_keeps_debug1_cgu_flag_scope_and_feature_closure(self):
        row = self.artifact()
        gate.profile(row, ['lua'], test=False)
        for changed in [dict(row, features=[]), dict(row, profile={**row['profile'], 'debuginfo': 0}),
                dict(row, profile={**row['profile'], 'test': True})]:
            with self.assertRaises(InvalidEvidence):
                gate.profile(changed, ['lua'], test=False)

    def test_command_raw_content_and_exact_argv_are_both_bound(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            evidence = self.directory(root, {'parent/test.stdout': b'actual result', 'parent/test.stderr': b''})
            command = {'command': ['/actual/test', 'module::exact', '--exact'], 'exit_code': 0,
                'started_ns': 10, 'finished_ns': 20,
                'stdout': {'path': gate.OLD_ROOT + 'parent/test.stdout', **evidence.identity('parent/test.stdout')},
                'stderr': {'path': gate.OLD_ROOT + 'parent/test.stderr', **evidence.identity('parent/test.stderr')}}
            gate.bind_command(evidence, {'parent/test': command}, 'parent/test', command['command'])
            for changes in [{'exit_code': 101}, {'finished_ns': 9}, {'timed_out': True}]:
                with self.assertRaises(InvalidEvidence):
                    gate.bind_command(evidence, {'parent/test': {**command, **changes}}, 'parent/test')
            with self.assertRaises(InvalidEvidence):
                gate.bind_command(evidence, {'parent/test': command}, 'parent/test', ['/different/test'])
            changed = copy.deepcopy(command); changed['stdout']['sha256'] = '0' * 64
            with self.assertRaises(InvalidEvidence):
                gate.bind_command(evidence, {'parent/test': changed}, 'parent/test')

    def test_actual_feature_flags_and_manual_driver_externs_are_unique(self):
        argv = ['rustc', '--cfg', 'feature="lua"', '--cfg', 'test', '--extern', 'core=/target/core.rlib']
        self.assertEqual(gate.cfg_features(argv), ['lua'])
        self.assertEqual(gate.dependency_flags(argv), {'core': '/target/core.rlib'})
        with self.assertRaises(InvalidEvidence):
            gate.cfg_features(argv + ['--cfg', 'feature="lua"'])
        with self.assertRaises(InvalidEvidence):
            gate.dependency_flags(argv + ['--extern', 'core=/target/other.rlib'])

    def test_original_bare_codegen_yes_is_only_a_record_spelling(self):
        argv = ['rustc', '-C', 'opt-level=3', '-C', 'debuginfo=1', '-C', 'codegen-units=1', '-C', 'linker-plugin-lto']
        actual = {**gate.native_codegen(argv, final_link=False), 'argv': argv}
        recorded = {'argv': argv, 'resolved_codegen': {**actual['resolved_codegen'], 'linker-plugin-lto': 'yes'}}
        self.assertTrue(gate.recorded_codegen_matches(recorded, actual))
        self.assertEqual(actual['resolved_codegen']['linker-plugin-lto'], '')
        for key, value in [('opt-level', '2'), ('linker-plugin-lto', 'no')]:
            changed = copy.deepcopy(recorded); changed['resolved_codegen'][key] = value
            self.assertFalse(gate.recorded_codegen_matches(changed, actual))
        explicit = argv[:-1] + ['linker-plugin-lto=']
        explicit_actual = {**gate.native_codegen(explicit, final_link=False), 'argv': explicit}
        self.assertFalse(gate.recorded_codegen_matches({**recorded, 'argv': explicit}, explicit_actual))
        self.assertTrue(gate.recorded_codegen_matches({'argv': explicit, 'resolved_codegen': explicit_actual['resolved_codegen']}, explicit_actual))

    def test_actual_dependency_signatures_do_not_use_fresh_or_hash_paths_as_features(self):
        row = self.artifact(); changed = copy.deepcopy(row)
        changed['fresh'] = True; changed['filenames'] = ['/target/a-different-content-address.rlib']
        self.assertEqual(gate.artifact_signature([row]), gate.artifact_signature([changed]))
        changed['features'] = []
        self.assertNotEqual(gate.artifact_signature([row]), gate.artifact_signature([changed]))
        self.assertEqual(len(gate.artifact_signature([row, changed])), 2)
        self.assertNotEqual(gate.artifact_signature([row]), gate.artifact_signature([row, row]))

    def test_host_and_target_variants_keep_their_actual_profiles_and_multiplicity(self):
        target = self.artifact()
        host = copy.deepcopy(target)
        host['profile'].update(opt_level='0', debuginfo=0)
        actual = gate.artifact_signature([target, host, host])
        self.assertEqual(sorted(actual.values()), [1, 2])
        self.assertNotEqual(actual, gate.artifact_signature([target, host]))

    def role_fixture(self, root):
        role = 'parent'
        features = {'nazo-state-server': ['lua'], 'nazo-state': [], 'omnilua': [], 'lua-stdlib': [], 'nazo-lua-libraries': []}
        cargo = '/tools/1.100.0-x86_64-unknown-linux-gnu/bin/cargo'; rustc = cargo[:-5] + 'rustc'
        flags = {'opt-level': '3', 'debuginfo': '1', 'codegen-units': '1'}
        files, commands, rows, oracle_rows, invocations = {}, {}, [], [], []
        identity = {'commit': gate.SOURCE_PAIR[role][0], 'tree': gate.SOURCE_PAIR[role][1],
            'native_release_profile': gate.NATIVE_PROFILE, 'profile_environment': {'CARGO_INCREMENTAL': '0'},
            'runtime_libraries': {}, 'actual_codegen': {}, 'full_feature_verification': {}, 'artifact_files': {},
            'public_oracles': {'runtime_libraries': {}, 'executed': []},
            'common_driver_sources': {'lua_path_bench.rs': '1' * 64}, 'executables': {}, 'sources_unchanged': True}

        def raw_identity(raw):
            return {'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}

        def command(name, argv, raw=b''):
            name = role + '/' + name
            files[name + '.stdout'] = raw; files[name + '.stderr'] = b''
            commands[name] = {'command': argv, 'exit_code': 0, 'started_ns': 10, 'finished_ns': 20,
                'cwd': '/work/source',
                'stdout': {'path': gate.OLD_ROOT + name + '.stdout', **raw_identity(raw)},
                'stderr': {'path': gate.OLD_ROOT + name + '.stderr', **raw_identity(b'')}}

        def invocation(crate, kind, expected, extra):
            argv = [rustc, '--crate-name', crate, '--crate-type', 'bin' if kind == 'bin' else 'lib']
            if kind == 'test':
                argv += ['--test']
            opts = dict(flags)
            if kind in ('test', 'bin'):
                opts['lto'] = 'thin'
            else:
                opts['linker-plugin-lto'] = 'yes'
            if extra:
                opts['extra-filename'] = extra
            for key, value in opts.items():
                argv += ['-C', key if key == 'linker-plugin-lto' else key + '=' + value]
            for feature in expected:
                argv += ['--cfg', 'feature="' + feature + '"']
            invocations.append({'argv': argv, 'cwd': '/source'})
            return {'argv': argv, 'resolved_codegen': opts, 'lto_scope': 'fixture'}

        for package in [*features, 'serde_json', 'sha1', 'libc']:
            crate = package.replace('-', '_'); filename = '/work/target/lib' + crate + '-a.rlib'
            row = self.artifact(crate, filename); row['features'] = features.get(package, [])
            rows.append(row); oracle_rows.append(copy.deepcopy(row))
            compiled = invocation(crate, 'lib', row['features'], '-a')
            identity['actual_codegen'][package] = compiled
            identity['actual_codegen'][crate] = compiled
            body = b'!<arch>\nfixture library ' + package.encode(); body_id = raw_identity(body)
            identity['artifact_files'][filename] = body_id
            if package in features:
                relative = role + '/runtime-libraries/' + package + '.rlib'; files[relative] = body
                identity['runtime_libraries'][package] = {'path': filename, 'artifact_path': gate.OLD_ROOT + relative, **body_id}
                identity['public_oracles']['runtime_libraries'][package] = {'path': filename, **body_id}
                identity['full_feature_verification'][package] = {'features': row['features'], 'profile': row['profile']}
        server = self.artifact('nazo-state-server', '/work/target/server')
        server['target'].update(kind=['bin'], crate_types=['bin']); server['features'] = features['nazo-state-server']; server['executable'] = '/work/target/server'
        rows.append(server); identity['actual_codegen']['server'] = invocation('nazo_state_server', 'bin', server['features'], None)
        for kind in ('server', 'driver'):
            body = b'\x7fELF fixture ' + kind.encode(); files[role + '/' + kind] = body
            identity['executables'][kind] = {'path': gate.OLD_ROOT + role + '/' + kind, **raw_identity(body)}
        identity['artifact_files'][server['executable']] = raw_identity(files[role + '/server'])
        driver = [rustc, '--edition=2024', '--crate-name', 'lua_path_bench']
        for key, value in {**flags, 'lto': 'thin'}.items():
            driver += ['-C', key + '=' + value]
        for crate in sorted(gate.EXTERNS):
            driver += ['--extern', crate + '=/work/target/lib' + crate + '-a.rlib']
        driver += [gate.OLD_ROOT + 'common/lua_path_bench.rs', '-o', '/work/driver']
        identity['driver_codegen'] = driver; command('link-driver', driver)
        for target, exact in gate.EXACTS.items():
            row = self.artifact(target, '/work/target/' + target + '-test', test=True)
            row['target'].update(kind=['test'], crate_types=['bin']); row['features'] = features['nazo-state-server']; row['executable'] = row['filenames'][0]
            oracle_rows.append(row); compiled = invocation(target, 'test', row['features'], None)
            listing = (exact + ': test\nother::case: test\n').encode()
            raw = (f'\nrunning 1 test\ntest {exact} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.1s\n').encode()
            command('public-' + target + '-list', [row['executable'], '--list', '--format', 'terse'], listing)
            command('public-' + target, [row['executable'], exact, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'], raw)
            identity['public_oracles']['executed'].append({'target': target, 'name': exact, 'artifact': row,
                'codegen': compiled, 'stdout_sha256': hashlib.sha256(raw).hexdigest(), 'sha256': 'a' * 64})
        def cargo_stream(artifacts):
            return b''.join(json.dumps({'reason': 'compiler-artifact', **row}).encode() + b'\n' for row in artifacts) + b'{"reason":"build-finished","success":true}\n'
        # Saved Cargo artifacts also include their original reason field.
        rows = [{'reason': 'compiler-artifact', **row} for row in rows]
        oracle_rows = [{'reason': 'compiler-artifact', **row} for row in oracle_rows]
        for declared in identity['public_oracles']['executed']:
            declared['artifact'] = next(row for row in oracle_rows if row['target']['name'] == declared['target'])
        command('cargo-build', [cargo, 'build', '--locked', '--release', '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', '--bin', 'nazo-state-server'], cargo_stream(rows))
        command('public-oracle-build', [cargo, 'test', '--locked', '--release', '-p', 'nazo-state-server', '--no-run', '--message-format=json-render-diagnostics', '--test', 'lua_runtime', '--test', 'tcp'], cargo_stream(oracle_rows))
        files[role + '/cargo-artifacts.json'] = json.dumps(rows).encode()
        files[role + '/rustc-invocations.jsonl'] = b''.join(json.dumps(row).encode() + b'\n' for row in invocations)
        files[role + '/public-oracle-runtime-comparison.json'] = b'{"fixture":"raw comparison retained, not trusted as primary"}'
        for when in ('before', 'after'):
            command('source-manifest-' + when, ['python3', 'tools/source_manifest.py', 'check'], b'{"passed":true,"files":2,"failures":[]}')
        files[role + '/identity.json'] = json.dumps(identity).encode()
        command('checkout', ['git', 'checkout', '--detach', '--force', identity['commit']])
        evidence = self.directory(root, files)
        manifest = {'builds': {role: identity}, 'target_directory': '/work/target', 'source_directory': '/work/source',
            'protocol': {'build': {'expected_features': features}}}
        sources = {role + '/source_manifest_expected': {'files': 2}, 'common/lua_path_bench.rs': {'sha256': '1' * 64}}
        return evidence, manifest, commands, sources

    def test_whole_role_links_actual_cargo_flags_bodies_and_two_public_exacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            evidence, manifest, commands, sources = self.role_fixture(Path(tmp))
            result = gate.verify_role('parent', evidence, manifest, commands, sources)
            self.assertEqual(len(result['runtime_bodies']), 5)
            self.assertEqual(len(result['public_exacts']), 2)
            self.assertTrue(all(item['passed'] == 1 and item['failed'] == 0 for item in result['public_exacts']))
            self.assertEqual(set(result['executables']), {'server', 'driver'})

    def test_whole_role_refuses_recorded_pass_when_actual_stdout_names_another_test(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); evidence, manifest, commands, sources = self.role_fixture(root)
            path = root / 'parent/public-tcp.stdout'; raw = path.read_bytes().replace(gate.EXACTS['tcp'].encode(), b'other::case')
            path.write_bytes(raw)
            commands['parent/public-tcp']['stdout'].update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
            evidence = gate.OriginalEvidence(directory=root)
            with self.assertRaisesRegex(InvalidEvidence, 'raw named public exact'):
                gate.verify_role('parent', evidence, manifest, commands, sources)

    def test_original_clock_order_does_not_normalize_or_accept_overlapping_hosts(self):
        commands = [{'name': 'compile', 'started_ns': 100, 'finished_ns': 200},
            {'name': 'public-exact', 'started_ns': 201, 'finished_ns': 240}]
        proof = gate.original_command_order(commands, 99, 250)
        self.assertEqual(proof['original_started_ns'], 99)
        self.assertEqual(proof['commands'], 2)
        for altered in [[commands[1], commands[0]],
            [commands[0], {**commands[1], 'started_ns': 199}],
            [commands[0], {**commands[1], 'finished_ns': 251}]]:
            with self.assertRaises(InvalidEvidence):
                gate.original_command_order(altered, 99, 250)


if __name__ == '__main__':
    unittest.main()
