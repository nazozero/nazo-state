#!/usr/bin/env python3
"""Finite set/ownership model for EDGE_SUPPORT.md, not the Rust algorithm.

Acquisition and atomic ordering are supplied by the previous models. This
model explores valid retained capabilities, edge cuts, owner arrival, and
one-shot death consumption. Native allocation ids are distinct from addresses.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import itertools
import json
from pathlib import Path


@dataclass(frozen=True)
class Entry:
    identity: int
    address: int
    cached_hash: int


@dataclass
class View:
    support: tuple[int, ...]
    births: list[int]
    removed: tuple[int, ...]
    previous: int | None
    alive: bool = True


class World:
    def __init__(self, initial=(0, 1), constant_hash=False):
        self.entries = {}
        self.live = set()
        self.views = []
        self.current = -1
        self.known = set()
        self.owners = {}       # address -> unique native identity
        self.pending = {}      # address -> (death identity, cached hash)
        self.consumed = set()  # independent oracle, not a proposed runtime field
        self.violations = []
        self.discarded = []
        self.reclaimed = []
        self.constant_hash = constant_hash
        self.publish(initial, initial)

    def publish(self, support, births=(), addresses=None, allow_resurrection=False):
        support, births = tuple(support), tuple(births)
        before = set() if self.current == -1 else set(self.views[self.current].support)
        if not allow_resurrection:
            assert set(support) <= before | set(births)
        assert set(births) <= set(support)
        for identity in births:
            assert identity not in self.entries
            address = addresses[identity] if addresses else 16 * (identity + 1)
            assert all(self.entries[o].address != address for o in self.live)
            cached_hash = 7 if self.constant_hash else identity % 2
            self.entries[identity] = Entry(identity, address, cached_hash)
            self.live.add(identity)
        assert set(support) <= self.live
        previous = None if self.current == -1 else self.current
        self.views.append(View(support, list(births), tuple(sorted(before - set(support))), previous))
        self.current = len(self.views) - 1

    def chain(self):
        result, p = [], self.current
        while p is not None:
            assert p not in result
            result.append(p)
            p = self.views[p].previous
        return result

    def consume(self, view_id):
        view = self.views[view_id]
        if view_id in self.consumed and view.removed:
            self.violations.append(f"publication edge {view_id} delivered death twice")
        self.consumed.add(view_id)
        for identity in view.removed:
            entry = self.entries[identity]
            if entry.address in self.pending:
                assert self.pending[entry.address][0] == identity
            self.pending[entry.address] = (identity, entry.cached_hash)

    def collect(self, cut, roots=(), entry_guards=(), *, duplicate_boundary=False,
                drop_missing=False, hash_only=False):
        roots, entry_guards = set(roots), set(entry_guards)
        assert cut in self.chain()
        assert set(self.views[cut].support) <= self.live
        for root in roots:
            assert self.views[root].alive
            assert set(self.views[root].support) <= self.live
        assert entry_guards <= self.live

        previous = self.views[cut].previous
        self.views[cut].previous = None
        if previous is not None:
            self.consume(cut)
        p = previous
        while p is not None:
            assert p not in self.known
            self.known.add(p)
            nxt = self.views[p].previous
            if nxt is not None or duplicate_boundary:
                self.consume(p)
            p = nxt

        # A full Root retains its View AND its birth owners. Other views can
        # transfer raw ownership tokens without accessing/copying native T.
        for p in tuple(sorted(self.known)):
            if p in roots:
                continue
            view = self.views[p]
            for identity in view.births:
                address = self.entries[identity].address
                assert address not in self.owners
                self.owners[address] = identity
            view.births = []
            view.alive = False
            self.known.remove(p)

        entry_addresses = {self.entries[o].address for o in entry_guards}
        tested = blocked = owner_wait = 0
        for address, (death_identity, cached_hash) in tuple(self.pending.items()):
            if drop_missing and address not in self.owners:
                self.discarded.append(death_identity)
                del self.pending[address]
                continue
            held = address in entry_addresses
            for p in roots & self.known:
                if held:
                    break
                # The Rust candidate would search the cached-hash range, then
                # compare exact pointers. No native key dereference is required.
                for identity in self.views[p].support:
                    descriptor = self.entries[identity]
                    tested += 1
                    if descriptor.cached_hash == cached_hash:
                        if hash_only or descriptor.address == address:
                            held = True
                            break
            if held:
                blocked += 1
                continue
            if address not in self.owners:
                owner_wait += 1
                continue
            actual_owner = self.owners.pop(address)
            del self.pending[address]  # both tokens disappear BEFORE free/reuse
            if actual_owner != death_identity:
                self.violations.append(
                    f"stale death {death_identity} selected reused owner {actual_owner}")
            self.live.remove(actual_owner)
            self.reclaimed.append(actual_owner)

        # The collector's own protected cut root is an implicit Root guard.
        required = (set(self.views[self.current].support)
                    | set(self.views[cut].support) | entry_guards)
        for p in roots:
            required.update(self.views[p].support)
        if not required <= self.live:
            self.violations.append(f"freed required identities {sorted(required - self.live)}")
        owner_ids = list(self.owners.values())
        for view in self.views:
            if view.alive:
                owner_ids.extend(view.births)
        assert len(owner_ids) == len(set(owner_ids))
        assert set(owner_ids) == self.live
        return {"pending": len(self.pending), "blocked": blocked,
                "owner_wait": owner_wait, "membership_descriptor_tests": tested}


def histories(depth=3, capacity=3):
    def visit(supports, births, next_id, remaining):
        if not remaining:
            yield supports, births
            return
        current = supports[-1]
        for keep_count in range(len(current) + 1):
            for keep in itertools.combinations(current, keep_count):
                for fresh_count in (0, 1):
                    if len(keep) + fresh_count > capacity:
                        continue
                    fresh = (next_id,) if fresh_count else ()
                    yield from visit(supports + (keep + fresh,), births + (fresh,),
                                     next_id + fresh_count, remaining - 1)
    yield from visit(((0, 1),), ((0, 1),), 2, depth)


def exhaustive():
    history_count = cases = passes = 0
    for supports, births in histories():
        history_count += 1
        all_entries = set().union(*(set(b) for b in births))
        root_sets = [()]
        root_sets.extend(itertools.combinations(range(len(supports)), 1))
        root_sets.extend(itertools.combinations(range(len(supports)), 2))
        entry_sets = [()] + [(o,) for o in sorted(all_entries)]
        for cut in range(len(supports)):
            for roots in root_sets:
                for entry_guards in entry_sets:
                    world = World(supports[0])
                    for support, born in zip(supports[1:], births[1:]):
                        world.publish(support, born)
                    world.collect(cut, roots, entry_guards)
                    assert not world.violations
                    # Release all guards; the next full cut must consume every
                    # remaining edge and discharge delayed owner/death pairs.
                    world.collect(world.current)
                    assert not world.violations
                    assert world.live == set(supports[-1])
                    assert not world.pending
                    before = set(world.consumed)
                    world.collect(world.current)
                    assert world.consumed == before
                    assert world.live == set(supports[-1])
                    assert not world.violations
                    cases += 1
                    passes += 3
    return {"history_length": 4, "maximum_entries_per_view": 3,
            "histories": history_count, "cut_and_guard_cases": cases,
            "collection_passes": passes, "violations": 0,
            "guards": "up to two Root guards and one Entry guard",
            "checks": ["current and held native entries survive", "unique owner tokens",
                       "quiescent dead entries drain", "repeat cuts do not redeliver"]}


def delayed_owner(drop_missing):
    world = World()
    world.publish((1,))
    first = world.collect(1, roots=(0,), drop_missing=drop_missing)
    pending_while_root_held = sorted(d[0] for d in world.pending.values())
    world.collect(1)
    return {"first_pass": first, "pending_while_birth_root_held": pending_while_root_held,
            "discarded_deaths": world.discarded,
            "live_after_guard_release": sorted(world.live),
            "current_support": [1],
            "leaked_dead_identities": sorted(world.live - {1})}


def reuse(duplicate):
    world = World((0,), constant_hash=True)
    world.publish(())
    world.collect(1)
    assert not world.live and world.views[1].previous is None
    world.publish((1,), (1,), addresses={1: 16})
    world.publish((1,))
    world.collect(3, duplicate_boundary=duplicate)
    return {"same_address": 16, "old_identity": 0, "fresh_identity": 1,
            "cut_boundary_has_old_removed_bytes": list(world.views[1].removed),
            "boundary_previous_is_null": world.views[1].previous is None,
            "live_after_second_cut": sorted(world.live), "current_support": [1],
            "violations": world.violations}


def owned_return(remove_death):
    world = World((0,), constant_hash=True)
    world.publish(())
    world.collect(1, entry_guards=(0,))
    address = world.entries[0].address
    assert world.owners[address] == 0 and world.pending[address][0] == 0
    assert 1 in world.consumed  # removal edge delivered before extraction
    del world.owners[address]
    if remove_death:
        del world.pending[address]
    # Successful extraction transfers the unique allocation to the caller;
    # the caller immediately drops it, making this address reusable.
    world.live.remove(0)
    world.publish((1,), (1,), addresses={1: address})
    world.publish((1,))
    world.collect(3)
    return {"same_address": address, "removal_edge_already_consumed": True,
            "removed_death_with_extracted_owner": remove_death,
            "live_after_return_drop_reuse": sorted(world.live),
            "current_support": [1], "violations": world.violations}


def resurrection():
    world = World((0,))
    world.publish(())
    world.publish((0,), allow_resurrection=True)
    # A collector pinned R1 before R2 appeared. R2 is unknown to this cut.
    world.collect(1, roots=(2,))
    return {"cut": 1, "unknown_successor": 2,
            "violations": world.violations, "live": sorted(world.live)}


def hash_membership(hash_only):
    world = World(constant_hash=True)
    world.publish((1,))
    world.publish((1,))
    world.collect(2, roots=(1,), hash_only=hash_only)
    return {"cached_hash": 7, "retained_root_support": [1],
            "dead_candidate": 0, "live": sorted(world.live),
            "unnecessarily_retained": sorted(world.live - {1}),
            "safety_violations": world.violations}


def alias_negative():
    before = {"left": 0, "right": 0}
    after = {"right": 0}
    true_death = set(before.values()) - set(after.values())
    naive_death = {before[k] for k in before.keys() - after.keys()}
    assert not true_death and naive_death == {0}
    return {"before": before, "after": after, "true_death_support": [],
            "incorrect_slot_removal_death": [0],
            "failure": "identity 0 remains current through its right-hand alias"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    good_owner, bad_owner = delayed_owner(False), delayed_owner(True)
    good_reuse, bad_reuse = reuse(False), reuse(True)
    good_return, bad_return = owned_return(True), owned_return(False)
    good_hash, bad_hash = hash_membership(False), hash_membership(True)
    bad_resurrection = resurrection()
    assert not good_owner["leaked_dead_identities"]
    assert bad_owner["leaked_dead_identities"] == [0]
    assert not good_reuse["violations"] and good_reuse["live_after_second_cut"] == [1]
    assert bad_reuse["violations"] and not bad_reuse["live_after_second_cut"]
    assert not good_return["violations"]
    assert good_return["live_after_return_drop_reuse"] == [1]
    assert bad_return["violations"] and not bad_return["live_after_return_drop_reuse"]
    assert not good_hash["unnecessarily_retained"]
    assert bad_hash["unnecessarily_retained"] == [0]
    assert bad_resurrection["violations"]
    report = {
        "model": "publication-edge support and owner-arrival set model",
        "not_claimed": ["Rust implementation", "weak-memory verification",
                        "hardware measurement", "performance improvement"],
        "exhaustive_finite_cases": exhaustive(),
        "delayed_owner_positive": good_owner,
        "discard_missing_owner_negative": bad_owner,
        "one_shot_address_reuse_positive": good_reuse,
        "reconsume_cut_boundary_negative": bad_reuse,
        "owned_return_cleans_death_positive": good_return,
        "owned_return_retains_death_negative": bad_return,
        "resurrection_negative": bad_resurrection,
        "exact_pointer_membership_positive": good_hash,
        "hash_only_membership_negative": bad_hash,
        "physical_alias_removal_negative": alias_negative(),
        "private_staging_scope": "superseded unpublished births are not D and failed CAS emits no D",
    }
    encoded = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
