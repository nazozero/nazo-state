"""Bounded namespace model for immutable afterimages hard-linked at bucket homes.

Run with Python 3.10+. No filesystem calls. An atomic replacement of a home is
independently old or new before directory sync. Already-synced bytes are stable.
Content identity uses the full Python tuple, independent of any hash function.
"""
from collections import Counter
from dataclasses import dataclass
from functools import lru_cache
from itertools import combinations, product
import json


# Each of four dynamically populated buckets contains arbitrary keyed rows.
# The fixture routes by a table; entries include a second key in bucket zero.
ROUTE = {"hot": 0, "other": 0, "cold": 1, "token": 2, "sink": 3}
HOMES = range(4)


@dataclass(frozen=True)
class Record:
    # Tuple of (bucket, non-wrapping local generation, sorted complete row map).
    members: tuple

    def cell(self, bucket):
        for i, gen, rows in self.members:
            if i == bucket:
                return gen, rows
        raise ValueError("home outside object participants")


EMPTY = tuple(Record(((i, 0, ()),)) for i in HOMES)
START = tuple((0, ()) for _ in HOMES)
ACTIONS = ("pair", "hot", "expiry", "right_pair", "delete_cold", "keep_copy", "collision")


def workload(op, logical, tick):
    """Declared buckets, absolute afterimages and changes observed by the oracle."""
    if op == "pair":
        return {0, 1}, {"hot": (tick, None), "cold": (tick, tick + 2)}
    if op == "hot":
        return {0}, {"hot": (tick, None)}
    if op == "right_pair":
        return {2, 3}, {"token": (tick, None), "sink": (tick, tick + 4)}
    if op == "delete_cold":
        return {1}, {"cold": None}
    if op == "expiry":
        old = dict(logical[1][1]).get("cold")
        if old is None or old[1] is not None and old[1] <= tick:
            return {1}, {}
        return {1}, {"cold": (old[0], tick + 7)}
    if op == "keep_copy":
        # Keep cold even if absent or expired; only sink gets a generation bump.
        old = dict(logical[1][1]).get("cold")
        value = -1 if old is None or old[1] is not None and old[1] <= tick else old[0]
        return {1, 3}, {"sink": (value, None)}
    if op == "collision":
        return {0}, {"other": (tick, tick + 2)}
    raise ValueError(op)


def make_image(heads, updates):
    members = []
    for i in sorted({ROUTE[k] for k in updates}):
        gen, old_rows = heads[i].cell(i)
        rows = dict(old_rows)
        for key, value in updates.items():
            if ROUTE[key] == i:
                if value is None:
                    rows.pop(key, None)
                else:
                    rows[key] = value
        # Every non-Keep intent advances its bucket, including Delete(absent).
        members.append((i, gen + 1, tuple(sorted(rows.items()))))
    return Record(tuple(members))


def reference(logical, updates):
    # Compute from the independent logical prior, including a delete's absence.
    new = []
    for i, (gen, old) in enumerate(logical):
        rowmap = {k: v for k, v in old if k not in updates}
        rowmap.update({k: v for k, v in updates.items() if ROUTE[k] == i and v is not None})
        rows = tuple(sorted(rowmap.items()))
        touched = any(ROUTE[key] == i for key in updates)
        new.append((gen + touched, rows))
    return tuple(new)


@lru_cache(maxsize=50000)
def winners(heads):
    by_bucket = [dict() for _ in HOMES]
    for home, obj in enumerate(heads):
        obj.cell(home)  # misdirected canonical names are rejected
        for i, gen, rows in obj.members:
            prior = by_bucket[i].setdefault(gen, obj)
            if prior != obj:
                raise ValueError("same-generation conflict")
    return tuple(versions[max(versions)] for versions in by_bucket)


def state(heads):
    return tuple(obj.cell(i) for i, obj in enumerate(winners(heads)))


def subsets(seq):
    for n in range(len(seq) + 1):
        yield from combinations(seq, n)


def replace(heads, slots, obj):
    return tuple(obj if i in slots else h for i, h in enumerate(heads))


@lru_cache(maxsize=50000)
def repair_crashes(heads):
    target = winners(heads)
    pending = tuple(i for i in HOMES if heads[i] != target[i])
    # One stationary canonical link suffices to keep the whole object alive.
    for obj in set(target):
        assert any(heads[i] == target[i] == obj for i in HOMES)
    # After successful directory sync every canonical name is durable.
    # Earlier power cuts may retain arbitrary subsets.
    checks = 0
    for fixed in subsets(pending):
        cut = tuple(target[i] if i in fixed else h for i, h in enumerate(heads))
        assert winners(cut) == target
        checks += 1
        # Strictly fewer missing homes after any nonempty partial repair. Empty
        # choices are self-loops, so this induction covers arbitrary repetitions.
        if fixed and cut != target:
            repair_crashes(cut)
    return target, checks


def execution(prior, logical, ops, tick, counts):
    updates = []
    records = []
    declared = set()
    for op in ops:
        locks, delta = workload(op, logical, tick)
        if locks & declared:
            return set()
        declared.update(locks)
        updates.append(delta)
        records.append(make_image(prior, delta))
    counts["rounds_with_normal_form_entry"] += 1
    if len(ops) == 2:
        counts["two_disjoint_active_calls"] += 1
    touched = [tuple(i for i, _, _ in obj.members) for obj in records]
    next_states = set()
    for observed in product(*(subsets(group) for group in touched)):
        heads, expected = prior, logical
        for slots, obj, delta in zip(observed, records, updates):
            heads = replace(heads, slots, obj)
            if slots:
                expected = reference(expected, delta)
        assert state(heads) == expected, (ops, observed)
        full, ncuts = repair_crashes(heads)
        counts["first_crash_outcomes"] += 1
        counts["repair_subset_checks_including_repeated_inputs"] += ncuts
        assert state(full) == expected
        next_states.add((full, expected))
        # A SIGKILL can leave aliases readable without making them durable.
        # Crash before reopen-fsync may lose *all* visible aliases of a pending
        # operation, or persist a new one installed by repair. No API is admitted.
        # Any home of a txn selected by at least one observed alias can now be
        # old or new. An observed-empty txn has no source for repair to discover.
        candidates = [g if o else () for g, o in zip(touched, observed)]
        for survived in product(*(subsets(g) for g in candidates)):
            second_heads, second_expected = prior, logical
            for slots, obj, delta in zip(survived, records, updates):
                second_heads = replace(second_heads, slots, obj)
                if slots:
                    second_expected = reference(second_expected, delta)
            normalized, _ = repair_crashes(second_heads)
            assert state(normalized) == second_expected
            counts["sigkill_then_power_cut_before_reopen_fence"] += 1
        # ACK of a foreground call guarantees all its aliases were sealed;
        # subsequent independent unsealed decisions may survive in any subset.
        for i, group in enumerate(touched):
            if group and tuple(observed[i]) == group:
                counts["one_call_may_already_be_acked"] += 1
                assert all(full[bucket].cell(bucket) == records[i].cell(bucket) for bucket in group)
    return next_states


def acknowledged_chain():
    # A prepared an update of {hot,cold}, then pauses. B and dependent C seal
    # {token,sink} and {sink} before A's renames (a shared directory fsync
    # could otherwise also persist any already issued A renames).
    left = make_image(EMPTY, {"hot": (1, None), "cold": (1, None)})
    right = make_image(EMPTY, {"token": (7, None), "sink": (-1, None)})
    sealed = replace(EMPTY, (2, 3), right)
    token = dict(sealed[2].cell(2)[1])["token"][0]
    successor = make_image(sealed, {"sink": (token + 1, None)})
    sealed = replace(sealed, (3,), successor)
    assert sealed[2] == right and sealed[3] == successor
    nfirst = nsecond = 0
    for visible in subsets((0, 1)):
        heads = replace(sealed, visible, left)
        full, _ = repair_crashes(heads)
        assert state(full)[2:] == ((1, (("token", (7, None)),)),
                                   (2, (("sink", (8, None)),)))
        assert tuple(bool(rows) for _, rows in state(full)[:2]) == (bool(visible),) * 2
        nfirst += 1
        for survivors in subsets((0, 1) if visible else ()):
            second, _ = repair_crashes(replace(sealed, survivors, left))
            assert state(second)[2:] == state(full)[2:]
            assert tuple(bool(rows) for _, rows in state(second)[:2]) == (bool(survivors),) * 2
            nsecond += 1
    return {"initial_cuts": nfirst, "restart_then_power_loss": nsecond}


def negative_controls():
    pair = make_image(EMPTY, {"hot": (1, None), "cold": (1, None)})
    partial = replace(EMPTY, (0,), pair)
    assert dict(partial[1].cell(1)[1]) == {} and dict(state(partial)[1][1]) == {"cold": (1, None)}
    # Admit a writer on the only physical witness; its value depends on the
    # recovered hot=1, making the omitted cold=1 observable as an illegal history.
    observed_hot = dict(state(partial)[0][1])["hot"][0]
    successor = make_image(partial, {"hot": (observed_hot + 1, None)})
    wrong = replace(partial, (0,), successor)
    assert dict(state(wrong)[0][1])["hot"] == (2, None) and state(wrong)[1][1] == ()
    # Losing the generation floor on emptying a bucket resurrects hot from
    # the old transaction still named by cold. Omitting the row is safe only
    # with a winning snapshot for the *whole* bucket.
    linked = replace(EMPTY, (0, 1), pair)
    deleted = replace(linked, (0,), make_image(linked, {"hot": None}))
    assert state(deleted)[0] == (2, ())
    rolled = replace(deleted, (0,), EMPTY[0])
    assert dict(state(rolled)[0][1])["hot"] == (1, None)
    # Restoring all participating names+data to a prior valid checkpoint erases
    # the evidence of the last ACK. Both recovery inputs are identical.
    assert replace(replace(linked, (0,), EMPTY[0]), (1,), EMPTY[1]) == EMPTY
    # Different complete records claiming the same local generation conflict
    # even if the contents for the shared member happen to agree.
    rival = make_image(EMPTY, {"hot": (1, None), "cold": (9, None)})
    for bad, reason in [(replace(partial, (1,), rival), "same-generation conflict"),
                        (replace(EMPTY, (2,), pair), "home outside object participants")]:
        try:
            state(bad)
        except ValueError as err:
            assert str(err) == reason
        else:
            raise AssertionError("malformed namespace accepted")
    # SIGKILL after all renames but before dirsync can leave no missing names
    # for a read-only repair to install. Admitting a reader before a namespace
    # fence allows it to observe cold=1, then a power cut restores cold=absent.
    assert repair_crashes(linked)[0] == linked
    assert dict(state(linked)[1][1]).get("cold") != dict(state(EMPTY)[1][1]).get("cold")
    return ["point-local lookup before repair sees a partial transaction",
            "admit successor before repair erases cold dependent value",
            "reset empty-bucket generation resurrects old value",
            "whole accepted image rollback equals never-committed history",
            "reject conflicting owners claiming the same local generation",
            "reject canonical home outside the object's participant list",
            "unfenced open exposes process-visible state that power loss erases"]


def main():
    counts = Counter()
    sequences = [(op,) for op in ACTIONS] + list(combinations(ACTIONS, 2))
    frontier = {(EMPTY, START)}
    widths = [len(frontier)]
    for tick in range(1, 4):
        next_frontier = set()
        for heads, logical in frontier:
            for ops in sequences:
                next_frontier.update(execution(heads, logical, ops, tick, counts))
        frontier = next_frontier
        widths.append(len(frontier))
    print(json.dumps({"scope": "four buckets, seven operations, three foreground rounds, one or two disjoint calls per round",
                      "normalized_state_counts_by_depth": widths, "outcomes": dict(sorted(counts.items())),
                      "disjoint_ACK_chain": acknowledged_chain(), "negative_controls": negative_controls()}, indent=2))


if __name__ == "__main__":
    main()
