#!/usr/bin/env python3
"""Require U6/D8 actual tests; report O3 job success separately from raw audits."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
from contract import (COMMON_ORACLE_FILES, RUNTIME_INVENTORY, DIAGNOSTIC_FLAGS,
                      arm_contract, source_pins)
from owned import require, save


def comparable_closure(row, role):
    rows = row['build']['normalized_closure']
    diagnostic = [item for item in rows if item['target']['name'] == 'research_lua_stages']
    if role == 'parent':
        require(not diagnostic, 'U unexpectedly contains the D-only diagnostic test')
        return rows
    require(len(diagnostic) == 1 and diagnostic[0]['target']['kind'] == ['test']
            and diagnostic[0]['target']['crate_types'] == ['bin']
            and diagnostic[0]['profile']['test'] is True,
            'D must have exactly one additional diagnostic integration producer')
    return [item for item in rows if item is not diagnostic[0]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--summaries', type=Path, required=True)
    parser.add_argument('--normal-result', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    record = {'schema': 'pr158-lua-stage-attribution-r2/paired-verification', 'complete': False,
              'semantic_pair_complete': False, 'actual_passed_tests': 0,
              'normal_job_result': args.normal_result, 'performance_executions': 0,
              'normal_status_is_not_raw_elf_verification': True}
    try:
        pins = source_pins()
        rows = [json.loads(path.read_text()) for path in args.summaries.rglob('summary.json')]
        require(len(rows) == 2 and {row['role'] for row in rows} == {'parent', 'native'},
                'missing or duplicate actual arm summary')
        arms = {row['role']: row for row in rows}
        record['arms'] = arms
        for role, row in arms.items():
            wanted = arm_contract(role)
            require(row['complete'] is True and row['contracts_validated'] is True
                    and row['all_owned_groups_quiescent'] is True and not row['failures']
                    and not row['signals'], 'incomplete or failed correctness arm')
            require(row['source_before'] == row['source_after'], 'source changed during tests')
            source = row['source_before']; frozen = pins['arms'][role]
            require((source['commit'], source['tree'], source['parents']) ==
                    (frozen['commit'], frozen['tree'], frozen['parents']), 'actual source identity/parents differ')
            expected = [(item['target'], item['test']) for item in wanted['exact_tests']]
            require([(test['elf_label'], test['name']) for test in row['test_runs']] == expected,
                    'actual passing target order/count differs')
            for test in row['test_runs']:
                require(test['complete'] is True and test['passed'] is True and test['exit_code'] == 0
                        and test['announced_tests'] == [1] and test['announced_names'] == [test['name']]
                        and len(test['actual_summary']) == 1
                        and test['actual_summary'][0][:5] == ['ok', '1', '0', '0', '0']
                        and not test['panic_headers'], 'test is not exactly one ordinary clean pass')
            for stage in row['stages']:
                require(stage['exit_code'] == 0 and stage['waited'] is True and stage['quiescent'] is True
                        and not stage.get('timed_out') and not stage.get('signals')
                        and stage.get('interruption') is None, 'owned stage did not finish cleanly')
            labels = set(item['target'] for item in wanted['exact_tests'])
            actual_labels = set(row['elf_bodies'])
            require(labels <= actual_labels <= labels | {'unexecuted-server-bin'}, 'unexpected/missing actual ELF')
            require(all(item['roundtrip_verified'] is True for item in row['elf_bodies'].values()),
                    'an actual ELF lacks a complete lossless body')
            require(('unexecuted-server-bin' in actual_labels) == row['build']['unexecuted_binary_body_retained'],
                    'optional server body receipt disagrees')
            require(set(row['actual_oracle_rosters']) == labels, 'unexpected actual inventory target')
            for label in labels:
                inventory = (RUNTIME_INVENTORY if label == 'lua_runtime' else
                             [item['test'] for item in wanted['exact_tests'] if item['target'] == label])
                require(row['actual_oracle_rosters'][label] == sorted(inventory), 'actual target inventory differs')
            require(row['build']['fresh_all_local'] is True and row['performance_executions'] == 0,
                    'not the frozen fresh correctness build')
            require(row['actual_passed_tests'] == wanted['actual_passes_required'], 'wrong actual arm pass count')
            cfg = row['environment']['set'].get('CARGO_ENCODED_RUSTFLAGS')
            require(cfg == ('\x1f'.join(DIAGNOSTIC_FLAGS) if role == 'native' else None), 'wrong U/D compiler flags')
            record['actual_passed_tests'] += row['actual_passed_tests']
        parent, native = arms['parent'], arms['native']
        for field in ['registry_lock_checksums', 'rustc', 'cargo']:
            require(parent[field] == native[field], 'paired lock/compiler differs: ' + field)
        require(parent['helper'] == native['helper'], 'arms used different helpers/contracts')
        require(comparable_closure(parent, 'parent') == comparable_closure(native, 'native'),
                'Cargo closure differs beyond the exact D-only integration target')
        for path in COMMON_ORACLE_FILES:
            require(parent['source_before']['files'][path] == native['source_before']['files'][path],
                    'original common oracle bytes differ: ' + path)
        require(record['actual_passed_tests'] == 14, 'U6 plus D8 actual passes required')
        record['semantic_pair_complete'] = True
        require(args.normal_result == 'success', 'O3 U/D artifact jobs did not succeed')
        record['complete'] = True
    except BaseException as error:
        record['error'] = {'type': type(error).__name__, 'message': str(error)}
    finally:
        save(args.output, record)
    return 0 if record['complete'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
