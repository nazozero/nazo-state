#!/usr/bin/env python3
"""Independent in-place O3 semantic audit; no archived code or ELF execution.
Adapted from the completed scalar reviewer; exact source IDs and required test
count change, while compiler/profile/source/stream and execution checks remain.
"""
from pathlib import Path
import hashlib
import json
import re
import shlex
import zipfile

p = Path(__file__).resolve().parent
features = sorted(['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic',
                   'search', 'timeseries', 'vector'])
profile = {'opt_level': 3, 'lto': 'off', 'debug': 0, 'codegen_units': 128, 'jobs': 2}
required = {'native::search::cosine_query_tests::' + name for name in (
    'flat_query_norm_matches_original_distance_bits_for_every_precision',
    'flat_query_norm_preserves_large_dimension_accumulation_and_other_metrics',
    'flat_cosine_preparation_reuses_query_allocation_once',
    'flat_cosine_document_order_matches_old_metric_through_updates',
    'flat_cosine_nonfinite_hash_rows_keep_full_result_bits',
    'flat_cosine_empty_paths_keep_blob_validation_and_deadlines')}
required |= {'native::search::vector_selection_tests::' + name for name in (
    'flat_vector_prefix_matches_full_sort_with_filters_and_ranges',
    'flat_vector_selection_retains_nonfinite_total_order_and_key_ties',
    'flat_json_selection_uses_document_minima_through_updates_and_reinsertion',
    'zero_vector_prefix_keeps_blob_validation_and_deadline_errors',
    'graph_vector_prefix_matches_old_candidates_after_filter_growth_and_ranges')}
with zipfile.ZipFile(p / 'cosine-inplace-semantics-48802012398.zip') as z:
    r = json.loads(z.read('result.json'))
    assert r['passed'] and r['returncode'] == 0 and r['test_mode'] is True
    assert r['commit'] == '8aa3052c902ba23257fcc59b21bb217742c8c6cc'
    assert r['tree'] == '5da5ff82ad607e01e3f4b5200bdfd93af3a2825f'
    assert r['core_features'] == features and r['profile'] == profile
    assert r['workflow_environment']['GITHUB_SHA'] == '7b8f29c0d1ab262fc8019a875e0ef7247dc70d56'
    assert r['workflow_environment']['GITHUB_RUN_ID'] == '48802012398'
    assert r['workflow_environment']['GITHUB_RUN_ATTEMPT'] == '1'
    assert set(r['required_tests_ok']) == required and len(r['required_tests_ok']) == 11
    before, after = [json.loads(z.read(name)) for name in ('source-before.json', 'source-after.json')]
    assert before == after and before['head'] == r['commit'] and before['tree'] == r['tree']
    assert not before['dirty']
    for name, receipt in r['available_raw_streams'].items():
        data = z.read(name)
        assert len(data) == receipt['bytes'] and hashlib.sha256(data).hexdigest() == receipt['sha256']
    cargo = [json.loads(line) for line in z.read('cargo.jsonl').decode().splitlines()]
    assert [row for row in cargo if row.get('reason') == 'build-finished'] == [
        {'reason': 'build-finished', 'success': True}]
    core = [row for row in cargo if row.get('reason') == 'compiler-artifact'
            and row['target']['name'] == 'nazo_state' and row['profile']['test']]
    assert len(core) == 1 and core[0]['features'] == features
    assert core[0]['profile'] == {'opt_level': '3', 'debuginfo': 0,
        'debug_assertions': False, 'overflow_checks': False, 'test': True}
    stderr = z.read('cargo.stderr').decode()
    # Scope to the core and actual libtest invocation. Dependency environment
    # descriptions may span several lines and are irrelevant to this fence.
    commands = [shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
        for line in stderr.splitlines() if 'Running `' in line and
        ('--crate-name nazo_state ' in line or "'native::search::'" in line)]
    compile_commands = [words for words in commands if '--test' in words
        and '--crate-name' in words and words[words.index('--crate-name') + 1] == 'nazo_state']
    assert len(compile_commands) == 1
    words = compile_commands[0]
    assert r['toolchain']['rustc_executable']['path'] in words
    assert words[words.index('--target') + 1] == 'x86_64-unknown-linux-gnu'
    codegen = {}
    for i, word in enumerate(words[:-1]):
        if word == '-C':
            key, _, value = words[i + 1].partition('=')
            codegen.setdefault(key, []).append(value)
    for key, value in [('opt-level', '3'), ('lto', 'off'), ('codegen-units', '128')]:
        assert codegen[key] == [value]
    assert codegen.get('debuginfo', []) in ([], ['0'])
    actual_features = sorted(words[i + 1][9:-1] for i, word in enumerate(words[:-1])
        if word == '--cfg' and words[i + 1].startswith('feature="'))
    assert actual_features == features
    executable = core[0]['executable']
    execution = [words for words in commands if executable in words and 'native::search::' in words]
    assert len(execution) == 1 and executable == r['libtest_executable']['path']
    stdout = z.read('libtest.stdout').decode()
    outcomes = re.findall(r'^test (\S+) \.\.\. (\S+)$', stdout, re.M)
    assert len(outcomes) == len({name for name, _ in outcomes}) == 60
    assert all(result == 'ok' for _, result in outcomes)
    assert required <= {name for name, _ in outcomes}
    assert '60 passed; 0 failed; 0 ignored; 0 measured; 175 filtered out' in stdout
    review = {'run': 48802012398, 'job': 150042260123, 'artifact': 16532090542,
        'passed': True, 'original_scalar_reviewer_sha256': 'b5753283d5e287bb6ee73b91ae7d5eb69ea1202c4fbcc7ead7361ad1b4b44bf9',
        'source': {'commit': r['commit'], 'tree': r['tree'],
        'tracked_files': len(before['files']), 'before_after_identical': True},
        'features': features, 'profile': profile, 'actual_codegen': codegen, 'test_mode': True,
        'actual_test_executable_record': r['libtest_executable'],
        'artifact_execution_binding_verified': True,
        'elf_limit': 'ELF excluded from archive; recorded hash retained and compiler artifact path bound '
                     'to verbose libtest execution. No ELF extraction or local execution.',
        'tests_executed': 60, 'tests_ok': 60, 'tests_failed': 0, 'tests_ignored': 0,
        'nonsearch_filtered_out': 175, 'required_tests_ok': sorted(required),
        'raw_stream_receipts_verified': len(r['available_raw_streams']),
        'elapsed_seconds': r['elapsed_seconds'], 'retry_policy': r['retry_policy']}
    (p / 'semantic-independent-review.json').write_text(json.dumps(review, indent=2) + '\n')
    (p / 'semantic-result.json').write_bytes(z.read('result.json'))
    (p / 'semantic-libtest.stdout').write_bytes(z.read('libtest.stdout'))
    print(json.dumps({key: value for key, value in review.items()
        if key not in ('required_tests_ok', 'actual_test_executable_record', 'actual_codegen')}, indent=2))
