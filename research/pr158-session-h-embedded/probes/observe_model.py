"""Exhaustive small SC model for one live aggregate. No hardware/OS liveness claim.

A bit stands for the contribution of one update. Visible sets must be nested
across serialized reports, include completed operations, and be closed under
finish-before-start dependencies. A given sum can then use signed deltas.
The three writers may also publish synchronously in sequence. Each executes
one update on one of two lanes. A report samples both lanes once or twice.
"""
from functools import cache
from itertools import product

IDLE, SAMPLE, RETRY, CUT = range(4)
BEFORE, WRITTEN, CHECK, WAIT, DONE = range(5)

def visit(lanes, variant):
    count = [0, 0]
    n = len(lanes)
    masks = [sum(1 << i for i,l in enumerate(lanes) if l == k) for k in range(2)]

    @cache
    def explore(writers, parents, report, pc, phase, floor, seen, prior):
        completed = sum(1 << i for i,w in enumerate(writers) if w == DONE)
        applied = sum(1 << i for i,w in enumerate(writers) if w != BEFORE)
        for i,w in enumerate(writers):
            if w == DONE or w == WAIT and pc != 0:
                continue
            edge, next_phase, next_w = parents, phase, DONE
            if w == BEFORE:
                edge = parents[:i] + (completed,) + parents[i+1:]
                next_w = WRITTEN
            elif w == WRITTEN and phase != IDLE and variant != 'naive':
                next_w = CHECK
            elif w == CHECK:
                if phase == SAMPLE:
                    next_phase = RETRY
                if phase == CUT and variant != 'skip_wait':
                    next_w = WAIT
            explore(writers[:i] + (next_w,) + writers[i+1:], edge, report, pc,
                    next_phase, floor, seen, prior)
        def step(pc, phase, seen, floor=floor):
            explore(writers, parents, report, pc, phase, floor, seen, prior)
        if pc == 0:
            step(1, SAMPLE, 0, completed)
        elif pc in (1, 2, 5, 6):
            step(pc+1, phase, seen | (applied & masks[(pc-1)%4]))
        elif pc == 3 and phase == RETRY:
            step(4, IDLE, 0)
        elif pc == 4:
            step(5, CUT, 0)
        else:
            assert pc in (3,7)
            required = prior | floor
            for i, deps in enumerate(parents):
                if (seen >> i) & 1:
                    required |= deps
            count[int(bool(required & ~seen))] += 1
            if report == 0:
                explore(writers,parents,1,0,IDLE,0,0,seen)
    explore((BEFORE,)*n, (0,)*n, 0,0,IDLE,0,0,0)
    steps=explore.cache_info().currsize
    explore.cache_clear()
    return steps, *count

if __name__ == '__main__':
    for variant in ('naive','skip_wait','ledger'):
        runs = [visit(lanes,variant) for lanes in product(range(2), repeat=3)]
        nodes,valid,invalid = map(sum, zip(*runs))
        print(variant, 'nodes', nodes, 'valid report end states', valid, 'invalid', invalid)
        assert (invalid == 0) == (variant == 'ledger')
