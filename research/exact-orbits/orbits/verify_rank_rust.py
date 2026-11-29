#!/usr/bin/env python3
"""Drive native opaque values through every finite concrete certified action.

The reference map and visible-array decoder are independent Python code.
The Rust executable receives only residues, opaque serials and requests.
"""
import argparse
import hashlib
import itertools
import json
import subprocess
from pathlib import Path


def main():
    p = argparse.ArgumentParser()
    p.add_argument('candidate', type=Path)
    p.add_argument('binary', type=Path)
    p.add_argument('--out', type=Path, required=True)
    args = p.parse_args()
    data = json.loads(args.candidate.read_text())
    family = {tuple(s) for s in data['selected_normalized_exact_states']}
    decoder = {tuple(-1 if x < 0 else x // 2 for x in s): s for s in family}
    assert len(decoder) == len(family)
    universe = [3, 17, 83, 1009]
    cases = []
    requests = []

    def exact_from_visible(cells):
        residues = sorted({q for q, _ in cells if q is not None})
        visible = tuple(-1 if q is None else residues.index(q) for q, _ in cells)
        exact = decoder[visible]
        return {((q, exact[i] & 1)): (i, serial)
                for i, (q, serial) in enumerate(cells) if q is not None}

    # Expand every normalization class into every four-label embedding, which
    # includes interior insertion gaps, duplicates, and removal of last homes.
    for state in sorted(family):
        r = len({x // 2 for x in state if x >= 0})
        for labels in itertools.combinations(universe, r):
            cells = [(None, None) if x < 0 else (labels[x // 2], 100 + x)
                     for x in state]
            before = exact_from_visible(cells)
            encoded = ','.join('_' if q is None else f'{q}:{v}' for q, v in cells)
            for q in universe + [7777]:
                for h in [0, 1]:
                    for action in ['P', 'D', 'Q']:
                        serial = 1_000_000 + len(requests)
                        cases.append(f'{encoded} {action} {h} {q} {serial}')
                        requests.append((cells, before, action, (q, h), serial))
    run = subprocess.run([str(args.binary), '--cases'],
                         input='\n'.join(cases) + '\n', text=True,
                         capture_output=True, check=True, timeout=45)
    lines = run.stdout.splitlines()
    assert len(lines) == len(requests), (len(lines), len(requests))
    max_recourse = max_transfers = max_temporary = 0
    results_hash = hashlib.sha256()
    for line, request in zip(lines, requests):
        cells, before, action, key, serial = request
        status, returned, moved, transfers, temporary, physical = line.split()
        moved, transfers, temporary = map(int, (moved, transfers, temporary))
        returned = None if returned == '_' else int(returned)
        expected = {k: v for k, (_, v) in before.items()}
        old = expected.get(key)
        should_full = action == 'P' and key not in expected and len(expected) == 4
        assert status == ('full' if should_full else 'ok')
        if action == 'P' and not should_full:
            expected[key] = serial
        elif action == 'D':
            expected.pop(key, None)
        assert returned == (None if should_full else old)
        after_cells = []
        for token in physical.split(','):
            after_cells.append((None, None) if token == '_' else
                               tuple(map(int, token.split(':'))))
        after = exact_from_visible(after_cells)
        assert {k: v for k, (_, v) in after.items()} == expected
        survivors = before.keys() & after.keys()
        if action == 'P':
            # Value replacement does not change exact identity or position.
            survivors = before.keys() & after.keys()
        actual_moved = sum(before[k][0] != after[k][0] for k in survivors)
        assert moved == actual_moved <= 2
        assert transfers <= (2 if 'vacancy' in data['model'] else 3)
        if action == 'Q' or should_full or (action == 'D' and old is None):
            assert after_cells == cells and moved == transfers == temporary == 0
        max_recourse = max(max_recourse, moved)
        max_transfers = max(max_transfers, transfers)
        max_temporary = max(max_temporary, temporary)
        results_hash.update((line + '\n').encode())
    report = {
        'status': 'passed', 'model': data['model'],
        'all_finite_family_embeddings_checked': True,
        'native_requests_checked': len(requests),
        'max_endpoint_recourse': max_recourse,
        'max_native_survivor_transfers': max_transfers,
        'max_temporary_survivor_records': max_temporary,
        'opaque_serial_association_checked': True,
        'borrowed_get_and_exact_old_value_returns_checked': True,
        'full_insert_rejection_and_absent_operations_checked': True,
        'nonconsecutive_labels_and_external_absent_residue_checked': True,
        'output_sha256': results_hash.hexdigest(),
        'binary_sha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        'checker_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }
    args.out.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
