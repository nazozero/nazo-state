#!/usr/bin/env python3
"""Short author semantic/allocator-balance smoke; all timing fields discarded."""
import argparse
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    cases = []
    for mode, kind, shape in product(['plain', 'counted'], ['baseline', 'box', 'arena', 'direct'],
                                     ['scalar', 'owned64', 'inline4096']):
        binary = here / f'target/{mode}/debug/paid-location-census'
        completed = subprocess.run([str(binary), kind, shape, '17', '2'], capture_output=True, text=True)
        assert completed.returncode == 0, (mode, kind, shape, completed.stderr)
        data = json.loads(completed.stdout)
        assert data['final_lifetime'] == {'births': 34, 'drops': 34}
        phases = data['phases']
        assert [p['name'] for p in phases] == ['no-store-baseline', 'construct-empty', 'insert-n',
                                             'insert-another-n', 'remove-all', 'drop-empty-store']
        assert [p['operations'] for p in phases] == [0, 1, 17, 17, 34, 1]
        assert [p['resident_records'] for p in phases] == [0, 0, 17, 34, 0, 0]
        assert [p['lifetime_after']['births'] for p in phases] == [0, 0, 17, 34, 34, 34]
        assert [p['lifetime_after']['drops'] for p in phases] == [0, 0, 0, 0, 34, 34]
        assert phases[4]['removed_identity_checksum'] == 34 * 35 // 2
        if kind == 'direct':
            assert phases[4]['capacity']['cell_capacity'] == phases[3]['capacity']['cell_capacity']
            assert phases[4]['capacity']['resident_records'] == 0
        if mode == 'counted':
            assert data['allocator_mode'] == 'counted-system-glibc-usable'
            assert data['glibc_version']
            for p in phases:
                a, b = p['allocator_before'], p['allocator_after']
                acquired = b['requested_acquired_bytes'] - a['requested_acquired_bytes']
                released = b['requested_released_bytes'] - a['requested_released_bytes']
                assert b['requested_live_bytes'] == a['requested_live_bytes'] + acquired - released
                assert b['requested_peak_bytes'] >= max(a['requested_live_bytes'], b['requested_live_bytes'])
                assert b['usable_live_bytes'] >= b['requested_live_bytes']
                assert b['usable_peak_bytes'] >= max(a['usable_live_bytes'], b['usable_live_bytes'])
                assert b['failed_calls'] == a['failed_calls']
            assert phases[-1]['allocator_after']['requested_live_bytes'] == phases[0]['allocator_after']['requested_live_bytes']
            assert phases[-1]['allocator_after']['usable_live_bytes'] == phases[0]['allocator_after']['usable_live_bytes']
        else:
            assert data['allocator_mode'] == 'plain-system'
            assert all(p['allocator_before'] is None and p['allocator_after'] is None for p in phases)
        cases.append({'mode': mode, 'kind': kind, 'shape': shape, 'native_births': 34,
                      'native_drops': 34, 'passed': True,
                      'actual_binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest()})
    result = {'scope': 'author semantic and allocator-accounting smoke only; timing fields discarded',
              'rust_required': '1.100.0', 'cases': cases, 'all_passed': True,
              'source_sha256': {str(p.relative_to(here)): hashlib.sha256(p.read_bytes()).hexdigest()
                                for p in [*sorted((here / 'src').glob('*.rs')), here / 'Cargo.toml', here / 'Cargo.lock', Path(__file__)]}}
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'cases': len(cases), 'all_passed': True, 'output': str(args.output)}))


if __name__ == '__main__':
    main()
