#!/usr/bin/env python3
"""Six new grouped-swiss release semantic cases; discard every timing field."""
import argparse
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise SystemExit('refuse to overwrite existing smoke evidence')
    here = Path(__file__).resolve().parent
    cases = []
    for mode, shape in product(['plain', 'counted'], ['scalar', 'owned64', 'inline4096']):
        binary = here / f'target/{mode}/release/paid-location-census'
        completed = subprocess.run([str(binary), 'grouped-swiss', shape, '17', '2'],
                                   capture_output=True, text=True)
        assert completed.returncode == 0, (mode, shape, completed.stderr)
        data = json.loads(completed.stdout)
        assert data['kind'] == 'grouped-swiss' and data['shape'] == shape
        assert data['initial_keys'] == 17 and data['shards'] == 2
        assert data['final_lifetime'] == {'births': 34, 'drops': 34}
        phases = data['phases']
        assert [p['name'] for p in phases] == ['no-store-baseline', 'construct-empty', 'insert-n',
                                             'insert-another-n', 'remove-all', 'drop-empty-store']
        assert [p['operations'] for p in phases] == [0, 1, 17, 17, 34, 1]
        assert [p['resident_records'] for p in phases] == [0, 0, 17, 34, 0, 0]
        assert [p['lifetime_after']['births'] for p in phases] == [0, 0, 17, 34, 34, 34]
        assert [p['lifetime_after']['drops'] for p in phases] == [0, 0, 0, 0, 34, 34]
        assert phases[4]['removed_identity_checksum'] == 34 * 35 // 2
        # HashTable::capacity is insertion capacity, not the backing byte count.
        # Deletion may leave tombstones; retained table bytes are the invariant.
        grown, removed = phases[3]['capacity'], phases[4]['capacity']
        assert grown['resident_records'] == 34 and removed['resident_records'] == 0
        for field in ['physical_cells', 'cell_capacity_bytes', 'auxiliary_capacity_bytes']:
            assert removed[field] == grown[field]
        if mode == 'counted':
            assert data['allocator_mode'] == 'counted-system-glibc-usable'
            assert data['glibc_version']
            for phase in phases:
                before, after = phase['allocator_before'], phase['allocator_after']
                acquired = after['requested_acquired_bytes'] - before['requested_acquired_bytes']
                released = after['requested_released_bytes'] - before['requested_released_bytes']
                assert after['requested_live_bytes'] == before['requested_live_bytes'] + acquired - released
                assert after['requested_peak_bytes'] >= max(before['requested_live_bytes'], after['requested_live_bytes'])
                assert after['usable_live_bytes'] >= after['requested_live_bytes']
                assert after['usable_peak_bytes'] >= max(before['usable_live_bytes'], after['usable_live_bytes'])
                assert after['failed_calls'] == before['failed_calls']
            for field in ['requested_live_bytes', 'usable_live_bytes']:
                assert phases[-1]['allocator_after'][field] == phases[0]['allocator_after'][field]
        else:
            assert data['allocator_mode'] == 'plain-system'
            assert all(p['allocator_before'] is None and p['allocator_after'] is None for p in phases)
        cases.append({'mode': mode, 'kind': 'grouped-swiss', 'shape': shape, 'native_births': 34,
                      'native_drops': 34, 'passed': True, 'actual_binary_sha256': digest(binary)})
    sources = [*sorted((here / 'src').glob('*.rs')), here / 'Cargo.toml', here / 'Cargo.lock', Path(__file__)]
    grouped = here.parents[1] / 'grouped-swiss'
    sources.extend([*sorted((grouped / 'src').glob('*.rs')), grouped / 'Cargo.toml'])
    repo = here.parents[3]
    result = {'scope': 'author grouped-swiss semantic and allocator-accounting extension only; all timing fields discarded',
              'rust_required': '1.100.0', 'cases': cases, 'all_passed': True,
              'prior_four_engine_smoke_sha256': digest(here / 'semantic-smoke.json'),
              'source_sha256': {str(p.relative_to(repo)): digest(p) for p in sources}}
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'cases': len(cases), 'all_passed': True, 'output': str(args.output)}))


if __name__ == '__main__':
    main()
