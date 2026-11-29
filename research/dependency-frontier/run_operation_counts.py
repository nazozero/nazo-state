"""Deterministic structural counts, deliberately not a wall-time benchmark."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--frozen', required=True)
    parser.add_argument('--pair', required=True)
    parser.add_argument('--out', required=True)
    args = parser.parse_args()
    records = []
    for n in (1024, 65536):
        for family in ('tail', 'alternating'):
            for backend in ('dense', 'runs', 'pair'):
                cmd = ([args.pair, family, str(n)] if backend == 'pair'
                       else [args.frozen, backend, family, str(n)])
                result = subprocess.run(cmd, check=True, capture_output=True, text=True, timeout=30)
                record = json.loads(result.stdout)
                record['backend'] = backend
                assert record['events'] == n
                if backend == 'pair':
                    assert record['new_stamp_records'] == n
                    assert record['max_new_stamp_records_per_insert'] == 1
                    assert record['old_stamp_rewrites'] == record['color_index_records'] == 0
                else:
                    assert record['frozen'] == n
                    if family == 'tail':
                        assert record['records'] == (n if backend == 'dense' else 4)
                        assert record['max_records_per_insert'] == (n - 2 if backend == 'dense' else 2)
                    else:
                        assert record['records'] == n
                        assert record['max_records_per_insert'] == 2
                records.append(record)
    root = Path(__file__).resolve().parent
    receipt = {
        'status': 'all assertions passed', 'kind': 'deterministic operation counts',
        'hardware_timing_or_isolation_claim': False,
        'family_contract': {
            'tail': 'two independent seeds; universal tail; final event depends only on first seed',
            'alternating': 'two independent seeds; each later event depends on event two arrivals earlier',
        },
        'allocator_capacity_copies_counted': False,
        'note': 'Record counters are logical initialization/appends; Vec headers, allocation/capacity copies, effects and durability are additional.',
        'source_sha256': {name: hashlib.sha256((root/name).read_bytes()).hexdigest()
                          for name in ('frozen_cuts.rs', 'pair_clock.rs', 'run_operation_counts.py')},
        'cases': records,
    }
    Path(args.out).write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
