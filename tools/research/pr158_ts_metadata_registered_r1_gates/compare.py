#!/usr/bin/env python3
"""Require the six fresh source/profile cells and sixty-two actual positive tests."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
from contract import PROFILES, source_pins
from owned import require, save

LABELS = {'server-lib-test', 'tcp-integration', 'embedded-commands-integration', 'server-bin'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--summaries', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = {'schema': 'pr158-ts-metadata-registered-r1/paired-verification', 'complete': False,
              'actual_passed_tests': 0, 'actual_failed_tests_accepted': 0, 'performance_executions': 0}
    try:
        pins = source_pins()
        rows = [json.loads(path.read_text()) for path in args.summaries.rglob('summary.json')]
        expected_cells = {(role, profile) for role in ['parent', 'candidate'] for profile in PROFILES}
        cells = {(row['role'], row['profile']): row for row in rows}
        require(len(rows) == len(cells) == 6 and set(cells) == expected_cells, 'missing or duplicate actual cell')
        result['cells'] = [{'role': role, 'profile': profile, 'summary': cells[(role, profile)]}
                           for role, profile in sorted(cells)]
        for (role, profile_name), row in cells.items():
            profile = PROFILES[profile_name]
            require(row['complete'] is True and row['contracts_validated'] is True
                    and row['all_owned_groups_quiescent'] is True and not row['failures'], 'incomplete or failed cell')
            require(row['source_before'] == row['source_after'], 'source changed during gate')
            require(row['source_before']['commit'] == pins['arms'][role]['commit']
                    and row['source_before']['tree'] == pins['arms'][role]['tree'], 'wrong actual source leaf')
            selected = {group['label']: sorted(group['exact']) for group in profile['groups']}
            require(row['selected_oracle_rosters'] == selected, 'selected actual inventory differs')
            require(set(row['actual_oracle_rosters']) == set(selected), 'wrong actual inventory targets')
            for label, names in row['actual_oracle_rosters'].items():
                require(len(names) == len(set(names)) and set(selected[label]) <= set(names), 'actual inventory missing names')
            expected_order = [(group['label'], name) for group in profile['groups'] for name in group['exact']]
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
                    == profile['positive_tests_per_arm'], 'wrong positive count')
            result['actual_passed_tests'] += row['actual_passed_tests']
        for profile in PROFILES:
            parent, candidate = cells[('parent', profile)], cells[('candidate', profile)]
            for field in ['registry_lock_checksums', 'rustc', 'cargo', 'helper']:
                require(parent[field] == candidate[field], 'paired provenance differs: ' + field)
            require(parent['build']['normalized_closure'] == candidate['build']['normalized_closure'],
                    'paired actual Cargo closure differs: ' + profile)
            for path in pins["common_oracle_files"]:
                require(parent['source_before']['files'][path] == candidate['source_before']['files'][path],
                        'common oracle bytes differ: ' + path)
            require(parent['source_before']['common_oracle_regions'] == candidate['source_before']['common_oracle_regions'],
                    'common metadata test region differs')
            require(parent['actual_oracle_rosters'] == candidate['actual_oracle_rosters'], 'paired whole inventories differ')
            # Distinct producers/source headers are mandatory. Equal resulting bodies, if any,
            # are recorded rather than manufactured into a performance or stale-build conclusion.
            result.setdefault('paired_elf_body_equal', {})[profile] = {
                label: parent['elf_bodies'][label]['body'] == candidate['elf_bodies'][label]['body'] for label in LABELS}
        for role in ['parent', 'candidate']:
            sources = [cells[(role, profile)]['source_before'] for profile in PROFILES]
            require(all(source == sources[0] for source in sources), 'profiles used different source identities')
        require(result['actual_passed_tests'] == 62, 'wrong aggregate positive count')
        result['complete'] = True
    except BaseException as error:
        result['error'] = {'type': type(error).__name__, 'message': str(error)}
    finally:
        save(args.output, result)
    return 0 if result['complete'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
