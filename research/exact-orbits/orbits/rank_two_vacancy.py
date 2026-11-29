#!/usr/bin/env python3
"""Bounded positive-witness search; no accepted negative verdict.

Frozen input: m=u=4, no persistent origin bits, uniform rank equivariance,
endpoint survivor recourse <=2 with vacancy-executable acyclic moves.  z3 is discovery only.  Acceptance requires
the separate checker, which must not import this file.
"""
import argparse
import hashlib
import itertools as it
import json
import time
from pathlib import Path

import z3


def norm(state):
    residues = sorted({x // 2 for x in state if x >= 0})
    ranks = {q: i for i, q in enumerate(residues)}
    return tuple(-1 if x < 0 else 2 * ranks[x // 2] + x % 2 for x in state)


def generate():
    states = []
    by_keys = {}
    for k in range(5):
        for keys in it.combinations(range(8), k):
            group = []
            for positions in it.permutations(range(4), k):
                s = [-1] * 4
                for key, pos in zip(keys, positions):
                    s[pos] = key
                group.append(tuple(s))
            by_keys[frozenset(keys)] = group
            states.extend(group)
    normalized = sorted({norm(s) for s in states})
    index = {s: i + 1 for i, s in enumerate(normalized)}
    clauses = {(index[(-1,) * 4],)}
    by_visible = {}
    for s in normalized:
        visible = tuple(-1 if x < 0 else x // 2 for x in s)
        by_visible.setdefault(visible, []).append(index[s])
    for ids in by_visible.values():
        for a, b in it.combinations(ids, 2):
            clauses.add((-a, -b))
    for s in states:
        ks = frozenset(x for x in s if x >= 0)
        actions = [(ks - {x}, ks - {x}) for x in ks]
        if len(ks) < 4:
            actions.extend((ks | {x}, ks) for x in range(8) if x not in ks)
        pos = {x: i for i, x in enumerate(s) if x >= 0}
        for target_keys, survivors in actions:
            succ = set()
            for t in by_keys[target_keys]:
                tpos = {x: i for i, x in enumerate(t) if x >= 0}
                changed = [x for x in survivors if pos[x] != tpos[x]]
                cycle = (len(changed) == 2 and
                         pos[changed[0]] == tpos[changed[1]] and
                         pos[changed[1]] == tpos[changed[0]])
                if len(changed) <= 2 and not cycle:
                    succ.add(index[norm(t)])
            clauses.add(tuple([-index[norm(s)]] + sorted(succ)))
    return normalized, sorted(clauses)


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--prepare', action='store_true')
    p.add_argument('--timeout-ms', type=int, default=40000)
    args = p.parse_args()
    start = time.monotonic()
    states, clauses = generate()
    dimacs = f'p cnf {len(states)} {len(clauses)}\n' + ''.join(
        ' '.join(map(str, c)) + ' 0\n' for c in clauses)
    result = {
        'model': 'm4_u4_rank_equivariant_no_origin_two_vacancy_transfers',
        'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'formula_sha256': hashlib.sha256(dimacs.encode()).hexdigest(),
        'variables': len(states), 'clauses': len(clauses),
        'z3_version': z3.get_version_string(), 'timeout_ms': args.timeout_ms,
        'status': 'prepared_not_solved',
        'negative_verdict_allowed': False,
    }
    if not args.prepare:
        solver = z3.Solver()
        solver.set(timeout=args.timeout_ms, random_seed=26)
        xs = [z3.Bool(f's{i}') for i in range(1, len(states) + 1)]
        for clause in clauses:
            solver.add(z3.Or(*[xs[l - 1] if l > 0 else z3.Not(xs[-l - 1])
                              for l in clause]))
        verdict = solver.check()
        if verdict == z3.sat:
            model = solver.model()
            result['status'] = 'candidate_requires_independent_verification'
            result['selected_normalized_exact_states'] = [
                s for s, x in zip(states, xs) if z3.is_true(model.eval(x))]
        else:
            result['status'] = 'no_accepted_verdict'
            result['solver_reply'] = str(verdict)
            result['reason_unknown'] = solver.reason_unknown()
    result['wall_seconds_diagnostic_only'] = round(time.monotonic() - start, 6)
    args.out.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({k: v for k, v in result.items()
                      if k != 'selected_normalized_exact_states'}, indent=2))


if __name__ == '__main__':
    main()
