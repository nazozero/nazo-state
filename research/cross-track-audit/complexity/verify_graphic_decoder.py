#!/usr/bin/env python3
"""Independent exhaustive decoder oracle for the standalone Rust min-cut code."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import random
import subprocess


def parity(a, b):
    return (a & b).bit_count() % 2


def cost(q, hints, allowed):
    return sum(w for i, w in enumerate(hints) if q & (1 << i)) + sum(w for g, w in allowed if parity(q, g))


def optimum(h, target, hints, forbidden, allowed):
    values = [cost(q, hints, allowed) for q in range(1 << h)
              if parity(q, target) and not any(parity(q, g) for g in forbidden)]
    return min(values) if values else None


def cases():
    for h in range(1, 5):
        edges = [x for x in range(1, 1 << h) if x.bit_count() <= 2]
        for target in ([1] if h == 1 else [1, 3]):
            other = [x for x in edges if x != target]
            for coloring in itertools.product(range(3), repeat=len(other)):
                forbidden = [edge for edge, kind in zip(other, coloring) if kind == 1]
                allowed = [(edge, 1) for edge, kind in zip(other, coloring) if kind == 2]
                yield ('exhaustive_unit_cost', h, target, [1] * h, forbidden, allowed)
    rng = random.Random(20261129)
    for h in range(1, 13):
        edges = [x for x in range(1, 1 << h) if x.bit_count() <= 2]
        for _ in range(96 if h <= 8 else 24):
            target = rng.choice(edges)
            hints = [rng.randrange(4) for _ in range(h)]
            forbidden, allowed = [], []
            for edge in edges:
                kind = rng.randrange(5)
                if kind == 0:
                    forbidden.extend([edge] * rng.randrange(1, 3))
                elif kind in [1, 2, 3]:
                    allowed.extend((edge, rng.randrange(4)) for _ in range(rng.randrange(1, 4)))
            yield ('weighted_parallel', h, target, hints, forbidden, allowed)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    instances = list(cases())
    lines = ['|'.join([str(h), str(target), ','.join(map(str, hints)),
                       ','.join(map(str, forbidden)), ','.join(f'{g}:{w}' for g, w in allowed)])
             for _, h, target, hints, forbidden, allowed in instances]
    input_text = '\n'.join(lines) + '\n'
    result = subprocess.run([str(args.binary.resolve())], input=input_text, text=True, capture_output=True, check=True)
    outputs = result.stdout.splitlines()
    assert len(outputs) == len(instances)
    totals = {'cases': len(instances), 'exhaustive_unit_cost': 0, 'weighted_parallel': 0,
              'feasible': 0, 'infeasible': 0, 'basis_coefficients': 0}
    receipt_cases = []
    for case, answer in zip(instances, outputs):
        group, h, target, hints, forbidden, allowed = case
        totals[group] += 1
        expected = optimum(h, target, hints, forbidden, allowed)
        if answer == 'none':
            assert expected is None, case
            totals['infeasible'] += 1
            continue
        observed, q = map(int, answer.split(','))
        assert 0 <= q < (1 << h) and observed == expected
        assert parity(q, target) == 1 and all(parity(q, g) == 0 for g in forbidden)
        assert cost(q, hints, allowed) == observed
        # Independent basis-coordinate expansion: target one, forbidden zero,
        # every selected allowed raw contribution cancels its hint coefficient.
        coefficients = [parity(q, target)] + [parity(q, g) for g in forbidden]
        coefficients += [parity(q, g) ^ int(parity(q, g) == 1) for g, _ in allowed]
        assert coefficients == [1] + [0] * (len(coefficients) - 1)
        totals['basis_coefficients'] += len(coefficients)
        totals['feasible'] += 1
        if len(receipt_cases) < 8 or (h == 12 and len(receipt_cases) < 10):
            receipt_cases.append({'h': h, 'target': target, 'hint_costs': hints,
                                  'forbidden': forbidden, 'allowed': allowed, 'cost': observed, 'q': q})
    assert totals['exhaustive_unit_cost'] == 39871
    root = Path(__file__).parent
    out = {'status': 'passed', 'scope': 'fixed sparse binary decoder optimum; no global encoding-existence verdict',
           **totals, 'independence': 'Python exhaustive q, Rust contracted min-cut; no shared algorithm core',
           'h_unit_range': [1, 4], 'h_weighted_range': [1, 12], 'representative_witnesses': receipt_cases,
           'input_sha256': hashlib.sha256(input_text.encode()).hexdigest(),
           'output_sha256': hashlib.sha256(result.stdout.encode()).hexdigest(),
           'source_sha256': {file: hashlib.sha256((root / file).read_bytes()).hexdigest()
                             for file in ['graphic_decoder.rs', 'verify_graphic_decoder.py']},
           'original_H5_search_rerun': False, 'timings_recorded': False}
    args.output.write_text(json.dumps(out, indent=2) + '\n')
    print(json.dumps({'status': out['status'], **totals}))


if __name__ == '__main__':
    main()
