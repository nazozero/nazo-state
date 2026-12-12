#!/usr/bin/env python3
"""Require the four fresh source/profile cells and thirty actual positive tests."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
from contract import PROFILES, source_pins
from owned import require, save

LABELS = {'server-lib-test', 'client-tracking-integration'}
ORACLE_PATHS = [
    'crates/nazo-state-server/src/client/tracking/read_tests.rs',
    'crates/nazo-state-server/src/client/tracking/completion_tests.rs',
    'crates/nazo-state-server/tests/client_tracking.rs',
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--summaries', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = {'schema': 'pr158-tracking-read-shell-r1/paired-verification', 'complete': False,
              'actual_passed_tests': 0, 'actual_failed_tests_accepted': 0, 'performance_executions': 0}
    try:
        pins = source_pins()
        rows = [json.loads(path.read_text()) for path in args.summaries.rglob('summary.json')]
        expected_cells = {(role, profile) for role in ['parent', 'candidate'] for profile in PROFILES}
        cells = {(row['role'], row['profile']): row for row in rows}
        require(len(rows) == len(cells) == 4 and set(cells) == expected_cells, 'missing or duplicate actual cell')
        result['cells'] = [{'role': role, 'profile': profile, 'summary': cells[(role, profile)]}
                           for role, profile in sorted(cells)]
        for (role, profile_name), row in cells.items():
            profile = PROFILES[profile_name]
            require(row['complete'] is True and row['contracts_validated'] is True
                    and row['all_owned_groups_quiescent'] is True and not row['failures'], 'incomplete or failed cell')
            require(row['source_before'] == row['source_after'], 'source changed during gate')
            require(row['source_before']['commit'] == pins['arms'][role]['commit']
                    and row['source_before']['tree'] == pins['arms'][role]['tree'], 'wrong actual source leaf')
            require(row['actual_oracle_rosters'] == {
                'server-lib-test': sorted(profile['lib_inventory_exact']),
                'client-tracking-integration': sorted(profile['integration_exact'])}, 'actual ELF inventory differs')
            expected_order = [('server-lib-test', name) for name in profile['lib_exact']]
            expected_order += [('client-tracking-integration', name) for name in profile['integration_exact']]
            require([(test['elf_label'], test['name']) for test in row['test_runs']] == expected_order,
                    'actual execution order/roster differs')
            for test in row['test_runs']:
                require(test['complete'] is True and test['passed'] is True and test['exit_code'] == 0,
                        'a failed test cannot count as a positive')
                require(test['announced_tests'] == [1] and test['announced_names'] == [test['name']]
                        and len(test['actual_summary']) == 1 and test['actual_summary'][0][:5] == ['ok', '1', '0', '0', '0']
                        and not test['panic_headers'], 'zero/wrong/unexpected-panic test accepted')
            require(set(row['elf_bodies']) == LABELS
                    and all(x['roundtrip_verified'] is True for x in row['elf_bodies'].values()), 'missing complete actual ELF')
            require(row['build']['fresh_all_local'] is True and row['performance_executions'] == 0,
                    'not the frozen correctness producer')
            require(row['actual_passed_tests'] == row['expected_test_count'] == len(expected_order)
                    == profile['planned_passes_per_arm'], 'wrong positive count')
            result['actual_passed_tests'] += row['actual_passed_tests']
        for profile in PROFILES:
            parent, candidate = cells[('parent', profile)], cells[('candidate', profile)]
            for field in ['registry_lock_checksums', 'rustc', 'cargo', 'helper']:
                require(parent[field] == candidate[field], 'paired provenance differs: ' + field)
            require(parent['build']['normalized_closure'] == candidate['build']['normalized_closure'],
                    'paired actual Cargo closure differs: ' + profile)
            for path in ORACLE_PATHS:
                require(parent['source_before']['files'][path] == candidate['source_before']['files'][path],
                        'common oracle bytes differ: ' + path)
            for label in LABELS:
                require(parent['elf_bodies'][label]['body'] != candidate['elf_bodies'][label]['body'],
                        'paired actual test bodies unexpectedly identical: ' + profile + ':' + label)
        for role in ['parent', 'candidate']:
            require(cells[(role, 'full')]['source_before'] == cells[(role, 'no_lua')]['source_before'],
                    'feature profiles used different source identities')
        require(result['actual_passed_tests'] == 30, 'wrong aggregate positive count')
        result['complete'] = True
    except BaseException as error:
        result['error'] = {'type': type(error).__name__, 'message': str(error)}
    finally:
        save(args.output, result)
    return 0 if result['complete'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
