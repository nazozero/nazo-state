#!/usr/bin/env python3
"""Finite safe-successor cost audit. Address-line envelopes are not PMU events."""
import ast
import hashlib
import itertools
import json
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
SOURCE = HERE / 'harness/src/layouts/family.rs'
rows = SOURCE.read_text().split('= [', 1)[1].rsplit('];', 1)[0]
family = {tuple(x) for x in ast.literal_eval('[' + rows + ']')}

def normalize(s):
    order = sorted({x // 2 for x in s if x >= 0})
    return tuple(-1 if x < 0 else 2 * order.index(x // 2) + (x & 1) for x in s)

states = []
for s in itertools.product(range(-1, 8), repeat=4):
    live = [x for x in s if x >= 0]
    if len(live) == len(set(live)) and normalize(s) in family:
        states.append(s)
accepted = set(states)
edges = []
for before in states:
    live = {x for x in before if x >= 0}
    requests = [('delete', x) for x in sorted(live)]
    if len(live) < 4:
        requests += [('insert', x) for x in range(8) if x not in live]
    for kind, key in requests:
        target = live - {key} if kind == 'delete' else live | {key}
        survivors = live & target
        candidates = []
        for after in set(itertools.permutations(tuple(sorted(target)) + (-1,) * (4 - len(target)))):
            if after not in accepted:
                continue
            moves = [(before.index(x), after.index(x)) for x in survivors if before.index(x) != after.index(x)]
            if len(moves) > 2 or (len(moves) == 2 and moves[0] == moves[1][::-1]):
                continue
            current = list(before)
            if kind == 'delete':
                current[before.index(key)] = -1
            pending = list(moves)
            while pending:
                step = next((pair for pair in pending if current[pair[1]] < 0), None)
                assert step is not None
                a, b = step
                current[b], current[a] = current[a], -1
                pending.remove(step)
            if kind == 'insert':
                dst = after.index(key)
                assert current[dst] == -1
                current[dst] = key
            assert tuple(current) == after
            touched = {i for i in range(4) if before[i] != after[i]}
            candidates.append((len(moves), after, touched))
        assert candidates
        edges.append((before, kind, key, sorted(candidates, key=lambda c:(c[0],c[1]))))

def lines(touched, stride, offset):
    return frozenset(line for i in touched for line in range((offset+i*stride)//64, (offset+(i+1)*stride-1)//64+1))

results = []
example = None
strict_example = None
for stride in [8, 16, 24, 32, 40, 64, 72, 128, 256, 4096]:
    for offset in range(0, 64, 8):
        saved = extra = 0
        for before, kind, key, cs in edges:
            old = cs[0]
            new = min(cs, key=lambda c:(len(lines(c[2],stride,offset)),c[0],c[1]))
            delta = len(lines(old[2],stride,offset)) - len(lines(new[2],stride,offset))
            saved += delta
            extra += new[0] - old[0]
            if stride == 40 and offset == 0 and delta and new[0] > old[0] and strict_example is None:
                strict_example = dict(stride=stride,offset=offset,before=before,kind=kind,key=key,
                    old=dict(after=old[1],moves=old[0],lines=sorted(lines(old[2],stride,offset))),
                    new=dict(after=new[1],moves=new[0],lines=sorted(lines(new[2],stride,offset))))
            if delta and example is None:
                example = dict(stride=stride,offset=offset,before=before,kind=kind,key=key,
                    old=dict(after=old[1],moves=old[0],lines=sorted(lines(old[2],stride,offset))),
                    new=dict(after=new[1],moves=new[0],lines=sorted(lines(new[2],stride,offset))))
        if saved:
            results.append(dict(stride=stride,offset=offset,full_slot_line_envelopes_saved=saved,
                                extra_survivor_transfers=extra))
receipt = dict(source_sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
               normalized_states=len(family),concrete_states=len(states),requests=len(edges),
               candidates=sum(len(e[3]) for e in edges),geometries=80,
               improved_geometries=results,example=example,strict_extra_movement_example=strict_example,
               scope='Complete finite endpoint audit; full-slot address-line write envelopes, not measured stores/misses/cycles. Greedy local choice remains in closed family; no long-horizon optimality claimed.')
if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument('--output',type=Path,default=HERE/'results/layout-line-receipt.json')
    args=parser.parse_args()
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(receipt,indent=2)+'\n')
    print(json.dumps({k:v for k,v in receipt.items() if k != 'improved_geometries'},indent=2))
