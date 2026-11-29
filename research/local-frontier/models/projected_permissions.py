#!/usr/bin/env python3
"""Bounded SC interleaving model, independent of the Rust implementation.

No address reuse or weak-memory execution is enumerated. One or two readers
perform one lookup each; two mutators perform fixed transactions. Fresh native
births are preallocated, but remain private until the modeled publication.
"""

from collections import Counter, deque
from dataclasses import dataclass, replace
from hashlib import sha256
import argparse
import json
from pathlib import Path

EMPTY, LOOKUP = -1, -2


@dataclass(frozen=True)
class Reader:
    pc: int = 0
    node: int = -1


@dataclass(frozen=True)
class Writer:
    pc: int = 0
    cursor: int = 0
    deaths: tuple = ()
    projected: tuple = ()
    callbacks: int = 0


@dataclass(frozen=True)
class State:
    gates: tuple
    slots: tuple
    current: tuple
    readers: tuple
    writers: tuple
    private: tuple
    alive: frozenset
    read_counts: tuple
    snapshots: tuple = ()


def changed(xs, i, v):
    out = list(xs)
    out[i] = v
    return tuple(out)


class Model:
    def __init__(self, name, homes, footprints, writes, queries, variant="correct", rounds=1):
        self.name, self.homes = name, homes
        self.footprints, self.writes, self.queries = footprints, writes, queries
        self.variant = variant
        self.rounds = rounds
        self.ns, self.nr = max(homes) + 1, len(queries)
        self.gate_sets = tuple(tuple(sorted({homes[k] for k in f})) for f in footprints)
        self.births = tuple(tuple(2 + w * 2 + k for k in keys) for w, keys in enumerate(writes))
        self.node_home = {0: homes[0], 1: homes[1]}
        for w, keys in enumerate(writes):
            self.node_home.update({2 + w * 2 + k: homes[k] for k in keys})
        private = tuple(self.births)
        self.initial = State(
            gates=(EMPTY,) * self.ns,
            slots=(EMPTY,) * (self.ns * self.nr),
            current=(0, 1),
            readers=tuple(Reader() for _ in queries),
            writers=tuple(Writer(projected=(False,) * self.ns) for _ in writes),
            private=private,
            alive=frozenset((0, 1, *(n for b in self.births for n in b))),
            read_counts=(0,) * self.nr,
        )

    def slot(self, home, reader):
        return home * self.nr + reader

    def check(self, s):
        owners = Counter(s.current)
        for private in s.private:
            owners.update(private)
        for w in s.writers:
            if w.pc < 6:
                owners.update(w.deaths)
            elif w.pc == 6:
                owners.update(w.deaths[w.cursor:])
        if set(owners) != s.alive or any(n != 1 for n in owners.values()):
            return "native owner partition mismatch"
        for p, r in enumerate(s.readers):
            if r.pc in (3, 31, 4) and r.node not in s.alive:
                return f"reader {p} can use destroyed native {r.node}"
            if r.pc in (2, 3):
                home = self.homes[self.queries[p]]
                for w, state in enumerate(s.writers):
                    if state.pc == 3 and state.cursor < len(self.writes[w]):
                        if home in self.gate_sets[w]:
                            return "directory mutation overlaps an admitted lookup"
        for snap in s.snapshots:
            if snap not in ((0, 0), (1, 1)):
                return f"fractured declared-key read transaction {snap}"
        return None

    def next(self, s):
        for p, r in enumerate(s.readers):
            key = self.queries[p]
            home = self.homes[key]
            si = self.slot(home, p)
            if r.pc == 0:
                yield f"R{p} announce LOOKUP", replace(s, slots=changed(s.slots, si, LOOKUP), readers=changed(s.readers, p, Reader(1)))
            elif r.pc == 1:
                if s.gates[home] == EMPTY:
                    yield f"R{p} confirm open", replace(s, readers=changed(s.readers, p, Reader(2)))
                else:
                    yield f"R{p} reject closed gate", replace(s, slots=changed(s.slots, si, EMPTY), readers=changed(s.readers, p, Reader()))
            elif r.pc == 2:
                yield f"R{p} lookup native {s.current[key]}", replace(s, readers=changed(s.readers, p, Reader(3, s.current[key])))
            elif r.pc == 3:
                if self.variant == "narrowing_gap":
                    yield f"R{p} incorrect clear before projection", replace(s, slots=changed(s.slots, si, EMPTY), readers=changed(s.readers, p, Reader(31, r.node)))
                else:
                    yield f"R{p} project native {r.node}", replace(s, slots=changed(s.slots, si, r.node), readers=changed(s.readers, p, Reader(4, r.node)))
            elif r.pc == 31:
                yield f"R{p} late project native {r.node}", replace(s, slots=changed(s.slots, si, r.node), readers=changed(s.readers, p, Reader(4, r.node)))
            elif r.pc == 4:
                yield f"R{p} callback last native use", replace(s, readers=changed(s.readers, p, Reader(5, r.node)))
            elif r.pc == 5:
                yield f"R{p} clear permission", replace(s, slots=changed(s.slots, si, EMPTY), readers=changed(s.readers, p, Reader(6, r.node)), read_counts=changed(s.read_counts, p, s.read_counts[p] + 1))
            elif r.pc == 6 and s.read_counts[p] < self.rounds:
                yield f"R{p} reuse exclusive slot for next call", replace(s, readers=changed(s.readers, p, Reader()))

        for w, actor in enumerate(s.writers):
            gs, keys = self.gate_sets[w], self.writes[w]

            def advance(event, a, **kwargs):
                return event, replace(s, writers=changed(s.writers, w, a), **kwargs)

            if actor.pc == 0:
                if actor.cursor == len(gs):
                    yield advance(f"W{w} all gates held", replace(actor, pc=1, cursor=0))
                else:
                    home = gs[actor.cursor]
                    if s.gates[home] == EMPTY:
                        yield advance(f"W{w} close shard {home}", replace(actor, cursor=actor.cursor + 1), gates=changed(s.gates, home, w))
            elif actor.pc == 1:
                scans = tuple((h, p) for h in gs for p in range(self.nr))
                if actor.cursor == len(scans) or self.variant == "no_lookup_drain":
                    yield advance(f"W{w} lookup drain completed", replace(actor, pc=2, cursor=0))
                else:
                    home, p = scans[actor.cursor]
                    value = s.slots[self.slot(home, p)]
                    if value != LOOKUP:
                        projected = changed(actor.projected, home, actor.projected[home] or value >= 0)
                        yield advance(f"W{w} scan shard {home} R{p}: {value}", replace(actor, cursor=actor.cursor + 1, projected=projected))
            elif actor.pc == 2:
                snapshots = s.snapshots
                if not keys and len(self.footprints[w]) == 2:
                    values = tuple(0 if n < 2 else 1 + (n - 2) // 2 for n in s.current)
                    snapshots = (*snapshots, values)
                yield advance(f"W{w} once-only callback", replace(actor, pc=3, cursor=0, callbacks=actor.callbacks + 1), snapshots=snapshots)
            elif actor.pc == 3:
                if actor.cursor == len(keys):
                    yield advance(f"W{w} all changes installed", replace(actor, pc=4, cursor=0))
                else:
                    key = keys[actor.cursor]
                    native = 2 + w * 2 + key
                    old = s.current[key]
                    private = changed(s.private, w, tuple(n for n in s.private[w] if n != native))
                    yield advance(f"W{w} replace key {key}: {old}->{native}", replace(actor, cursor=actor.cursor + 1, deaths=(*actor.deaths, old)), current=changed(s.current, key, native), private=private)
            elif actor.pc == 4:
                if actor.cursor == len(gs):
                    yield advance(f"W{w} all gates reopened", replace(actor, pc=5, cursor=0))
                else:
                    home = gs[actor.cursor]
                    yield advance(f"W{w} reopen shard {home}", replace(actor, cursor=actor.cursor + 1), gates=changed(s.gates, home, EMPTY))
            elif actor.pc == 5:
                scans = tuple((n, p) for n in actor.deaths for p in range(self.nr) if actor.projected[self.node_home[n]])
                if actor.cursor == len(scans) or self.variant == "no_death_wait":
                    yield advance(f"W{w} exact permissions closed (or empty-drain certificate)", replace(actor, pc=6, cursor=0))
                else:
                    native, p = scans[actor.cursor]
                    value = s.slots[self.slot(self.node_home[native], p)]
                    if value != native:
                        yield advance(f"W{w} death {native} scan R{p}: {value}", replace(actor, cursor=actor.cursor + 1))
            elif actor.pc == 6:
                if actor.cursor == len(actor.deaths):
                    yield advance(f"W{w} complete", replace(actor, pc=7, cursor=0))
                else:
                    native = actor.deaths[actor.cursor]
                    yield advance(f"W{w} destroy or return unique native {native}", replace(actor, cursor=actor.cursor + 1), alive=s.alive - {native})


def explore(model, negative=False):
    queue = deque([model.initial])
    seen = {model.initial}
    parents = {model.initial: None} if negative else None
    edges, terminal, max_deaths = 0, 0, 0
    while queue:
        state = queue.popleft()
        error = model.check(state)
        if error:
            if not negative:
                raise AssertionError((model.name, error))
            trace = []
            while parents[state] is not None:
                previous, event = parents[state]
                trace.append(event)
                state = previous
            return {"name": model.name, "variant": model.variant, "error": error, "witness": trace[::-1], "visited_before_witness": len(seen)}
        max_deaths = max(max_deaths, sum(len(w.deaths) - (w.cursor if w.pc == 6 else len(w.deaths) if w.pc >= 7 else 0) for w in state.writers))
        terminal += all(r.pc == 6 for r in state.readers) and all(n == model.rounds for n in state.read_counts) and all(w.pc == 7 for w in state.writers)
        for event, new in model.next(state):
            edges += 1
            if new not in seen:
                seen.add(new)
                if parents is not None:
                    parents[new] = (state, event)
                queue.append(new)
    if negative:
        raise AssertionError(f"negative control did not fail: {model.variant}")
    return {"name": model.name, "variant": model.variant, "read_calls_per_slot": model.rounds, "states": len(seen), "transitions": edges, "terminal_states": terminal, "maximum_inflight_deaths": max_deaths, "violations": 0, "empty_drain_shortcut": True}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    cases = [
        ("disjoint_shards", (0, 1), ((0,), (1,)), ((0,), (1,)), (0,)),
        ("same_shard_disjoint_keys", (0, 0), ((0,), (1,)), ((0,), (1,)), (0,)),
        ("same_key_writers", (0, 0), ((0,), (0,)), ((0,), (0,)), (0,)),
        ("cross_shard_atomic_read_transaction", (0, 1), ((0, 1), (0, 1)), ((0, 1), ()), (0,)),
        ("two_reader_slot_scans", (0, 0), ((0,), (1,)), ((0,), (1,)), (0, 1)),
    ]
    positives = [explore(Model(*case)) for case in cases]
    reuse = Model(*cases[2], rounds=2)
    reuse.name = "same_key_writers_with_sequential_slot_reuse"
    positives.append(explore(reuse))
    negatives = [explore(Model(*cases[2], variant=v), negative=True) for v in ("no_lookup_drain", "no_death_wait", "narrowing_gap")]
    result = {"scope": "finite SC instructions; fresh exact identities; no allocator reuse or Rust weak-memory model", "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(), "positive": positives, "negative": negatives}
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
