#!/usr/bin/env python3
"""Independent explicit-set oracle for permanent colors / unresolved tail.

This is a new checker, not a modification of accepted expression-DAG evidence.
"""
from __future__ import annotations
import copy
import bisect
import hashlib
import itertools
import json
from pathlib import Path

EMPTY = ('cuts', -1, -1)


def subsets(n):
    for mask in range(1 << n):
        yield frozenset(i for i in range(n) if mask >> i & 1)


class Model:
    def __init__(self):
        self.n = 0
        self.rows = []  # immutable (color, latest_0, latest_1)
        self.active = None  # the two maxima of last nontrivial component
        self.births = []
        self.total_finalized = 0

    def state(self):
        return (self.n, tuple(self.rows), self.active, tuple(self.births), self.total_finalized)

    def contains(self, cert, event):
        if cert[0] == 'prefix':
            return 0 <= event <= cert[1]
        _, c0, c1 = cert
        if event < 0 or event > max(c0, c1):
            return False
        assert event < len(self.rows), 'cut read an unresolved row'
        return event <= (c0, c1)[self.rows[event][0]]

    def normalize(self, cert):
        if cert[0] == 'prefix' and cert[1] < len(self.rows):
            return ('cuts',) + self.rows[cert[1]][1:]
        return cert

    def combine(self, a, b, meet=False):
        a, b = self.normalize(a), self.normalize(b)
        if a[0] == 'prefix' and b[0] == 'prefix':
            return ('prefix', (min if meet else max)(a[1], b[1]))
        if a[0] == 'prefix' or b[0] == 'prefix':
            prefix, cuts = (a, b) if a[0] == 'prefix' else (b, a)
            return cuts if meet else prefix
        op = min if meet else max
        return ('cuts', op(a[1], b[1]), op(a[2], b[2]))

    def finalize(self, color):
        e = len(self.rows)
        latest = list(self.rows[-1][1:]) if self.rows else [-1, -1]
        latest[color] = e
        self.rows.append((color, *latest))
        self.total_finalized += 1

    def insert(self, parents):
        if any(p < 0 or p >= self.n for p in parents):
            return False
        dep = EMPTY
        for parent in parents:
            dep = self.combine(dep, self.births[parent])
        below = None
        if self.active is not None:
            below = tuple(self.contains(dep, x) for x in self.active)
            if below == (False, False):
                return False
        old_rows = tuple(self.rows)
        old_n = self.n
        if below in ((False, True), (True, False)):
            side = 0 if below == (False, True) else 1
            old_tail_end = self.n - 1
            while len(self.rows) < self.n:
                self.finalize(side)
            self.finalize(1 - side)
            top = list(self.active)
            if len(old_rows) < self.n:
                top[side] = old_tail_end
            top[1 - side] = self.n
            self.active = tuple(top)
            dep = self.normalize(dep)
            assert dep[0] == 'cuts'
            cuts = list(dep[1:])
            cuts[1 - side] = self.n
            birth = ('cuts', *cuts)
        else:
            # Every currently unresolved parent has a Prefix birth certificate.
            # One maximum such parent dominates every other dependency.
            cut = dep[1] + 1 if dep[0] == 'prefix' else len(self.rows)
            if cut == self.n:
                birth = ('prefix', self.n)
            else:
                assert cut < self.n
                while len(self.rows) < self.n:
                    self.finalize(0)
                self.finalize(1)
                self.active = (old_n - 1, old_n)
                dep = self.normalize(dep)
                assert dep[0] == 'cuts'
                birth = ('cuts', dep[1], old_n)
        self.n += 1
        self.births.append(birth)
        assert tuple(self.rows[:len(old_rows)]) == old_rows
        assert self.total_finalized == len(self.rows) <= self.n
        return True

    def encode(self, ideal):
        if not ideal:
            return EMPTY
        if max(ideal) >= len(self.rows):
            assert ideal == frozenset(range(max(ideal) + 1))
            return ('prefix', max(ideal))
        return ('cuts', *(max((x for x in ideal if self.rows[x][0] == c), default=-1)
                           for c in range(2)))

    def decode(self, cert):
        return frozenset(x for x in range(self.n) if self.contains(cert, x))


class RunStore:
    def __init__(self):
        self.runs = []
        self.f = 0
        self.latest = (-1, -1)

    def append_finalized(self, rows):
        old = tuple(self.runs)
        start = self.f
        while start < len(rows):
            color = rows[start][0]
            end = start + 1
            while end < len(rows) and rows[end][0] == color:
                end += 1
            other = self.latest[1 - color]
            self.runs.append((start, end, color, other))
            latest = list(self.latest)
            latest[color] = end - 1
            self.latest = tuple(latest)
            start = end
        self.f = len(rows)
        assert tuple(self.runs[:len(old)]) == old
        assert len(self.runs) - len(old) <= 2
        return len(self.runs) - len(old)

    def row(self, event):
        assert 0 <= event < self.f
        # This checker builds a start list for convenience; the actual sorted
        # run-array binary search needs no per-query list materialization.
        at = bisect.bisect_right([run[0] for run in self.runs], event) - 1
        lo, hi, color, other = self.runs[at]
        assert lo <= event < hi
        latest = [other, other]
        latest[color] = event
        return (color, *latest)

    def contains(self, cert, event):
        if cert[0] == 'prefix':
            return 0 <= event <= cert[1]
        if event < 0 or event > max(cert[1:]):
            return False
        color = self.row(event)[0]
        return event <= cert[1 + color]

    def normalize(self, cert):
        if cert[0] == 'prefix' and cert[1] < self.f:
            return ('cuts',) + self.row(cert[1])[1:]
        return cert

    def combine(self, a, b, meet=False):
        a, b = self.normalize(a), self.normalize(b)
        if a[0] == b[0] == 'prefix':
            return ('prefix', (min if meet else max)(a[1], b[1]))
        if a[0] == 'prefix' or b[0] == 'prefix':
            prefix, cuts = (a, b) if a[0] == 'prefix' else (b, a)
            return cuts if meet else prefix
        op = min if meet else max
        return ('cuts', op(a[1], b[1]), op(a[2], b[2]))

    def decode(self, cert, n):
        return frozenset(x for x in range(n) if self.contains(cert, x))


def main():
    counts = dict(posets_by_size={str(i): 0 for i in range(7)},
                  all_ideals=0, retained_certificates=0, pairwise_combinations=0,
                  accepted_insertions=0, rejected_width_three=0,
                  parent_aggregation_cases=0, finalized_rows=0,
                  max_rows_in_one_insertion=0, max_runs_in_one_insertion=0,
                  run_row_reconstructions=0, staged_dense_old_queries=0,
                  staged_run_old_queries=0)
    def explore(down, model, retained, runs):
        n = len(down)
        counts['posets_by_size'][str(n)] += 1
        ideals = [s for s in subsets(n) if all(down[x] <= s for x in s)]
        counts['all_ideals'] += len(ideals)
        old_by_set = {meaning: cert for cert, meaning in retained.items()}
        for ideal in ideals:
            cert = model.encode(ideal)
            assert model.decode(cert) == ideal
            retained.setdefault(cert, ideal)
        for cert, ideal in retained.items():
            assert model.decode(cert) == ideal
            assert runs.decode(cert, n) == ideal
            counts['retained_certificates'] += 1
        # Choose older representations when possible so combinations cross
        # finalization boundaries and mix Prefix with Cuts versions.
        chosen = [(old_by_set.get(ideal, model.encode(ideal)), ideal) for ideal in ideals]
        for (a, aset), (b, bset) in itertools.product(chosen, repeat=2):
            assert model.decode(model.combine(a, b)) == aset | bset
            assert model.decode(model.combine(a, b, True)) == aset & bset
            assert runs.decode(runs.combine(a, b), n) == aset | bset
            assert runs.decode(runs.combine(a, b, True), n) == aset & bset
            counts['pairwise_combinations'] += 2
        for event, row in enumerate(model.rows):
            assert runs.row(event) == row
            counts['run_row_reconstructions'] += 1
        if model.rows:
            assert model.active == model.rows[-1][1:]
        for c in range(2):
            chain = [x for x, row in enumerate(model.rows) if row[0] == c]
            assert all(a in down[b] for a, b in itertools.combinations(chain, 2))
        for tail in range(len(model.rows), n):
            assert down[tail] == frozenset(range(tail + 1))
        for e, cert in enumerate(model.births):
            assert model.decode(cert) == down[e]
        # Every possible parent list without repetition is tested against the
        # explicit union; repetition / reversed order are added on each subset.
        for parents in subsets(n):
            expect = frozenset().union(*(down[p] for p in parents))
            for supplied in (tuple(parents), tuple(reversed(sorted(parents))) * 2):
                dep = EMPTY
                for p in supplied:
                    dep = model.combine(dep, model.births[p])
                assert model.decode(dep) == expect
                counts['parent_aggregation_cases'] += 1
        if n == 6:
            return
        for predecessor in ideals:
            parents = tuple(p for p in predecessor
                            if not any(p != q and p in down[q] for q in predecessor))
            nxt = down + (predecessor | {n},)
            valid = not any(all(a not in nxt[b] and b not in nxt[a]
                                for a, b in itertools.combinations(triple, 2))
                            for triple in itertools.combinations(range(n + 1), 3))
            new = copy.deepcopy(model)
            before = new.state()
            accepted = new.insert(parents)
            assert accepted == valid
            if not accepted:
                assert new.state() == before
                counts['rejected_width_three'] += 1
                continue
            counts['accepted_insertions'] += 1
            created = len(new.rows) - len(model.rows)
            counts['finalized_rows'] += created
            counts['max_rows_in_one_insertion'] = max(
                counts['max_rows_in_one_insertion'], created)
            assert new.decode(new.births[-1]) == nxt[-1]
            new_runs = copy.deepcopy(runs)
            run_created = new_runs.append_finalized(new.rows)
            counts['max_runs_in_one_insertion'] = max(
                counts['max_runs_in_one_insertion'], run_created)
            # Partial dense row append cannot affect old membership, including
            # rejection of the not-yet-published new event handle.
            for complete_new_rows in range(created + 1):
                staged = copy.deepcopy(model)
                staged.rows = new.rows[:len(model.rows) + complete_new_rows]
                staged.n = n + 1
                for cert, meaning in retained.items():
                    assert staged.decode(cert) == meaning
                    counts['staged_dense_old_queries'] += n + 1
            # Only fully initialized new run records enter a readable index
            # prefix. No in-place incomplete record/unsafe Vec race is modeled.
            for complete_new_runs in range(run_created + 1):
                staged = copy.deepcopy(runs)
                staged.runs = new_runs.runs[:len(runs.runs) + complete_new_runs]
                staged.f = staged.runs[-1][1] if staged.runs else 0
                for cert, meaning in retained.items():
                    assert staged.decode(cert, n + 1) == meaning
                    counts['staged_run_old_queries'] += n + 1
            explore(nxt, new, dict(retained), new_runs)
    explore((), Model(), {}, RunStore())
    # Same four-event obstruction as the parent, but no old finalized row moves.
    model = Model()
    for parents in ((), (), (0, 1), (0,)):
        assert model.insert(parents)
    assert model.decode(model.births[2]) == {0, 1, 2}
    assert model.decode(model.births[3]) == {0, 3}
    # The unresolved-tail choice is essential: preassigning every universal
    # singleton a permanent zero color makes the second adversary branch fail.
    before = model.state()
    assert not model.insert((999,))
    assert model.state() == before
    result = {'status': 'all assertions passed', 'counts': counts,
              'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'model': 'sequential up-growing width2; permanent colored prefix and unresolved ordinal tail',
              'all_old_rows_immutable': True,
              'every_event_finalized_at_most_once': True,
              'no_free_relation_oracle_in_modeled_algorithm': True,
              'unresolved_event_interpretation': 'Prefix certificates; no permanent color yet',
              'proof_kernel_or_concurrent_durability_validation': False}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
