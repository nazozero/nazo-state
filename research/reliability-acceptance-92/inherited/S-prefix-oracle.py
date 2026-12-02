#!/usr/bin/env python3
"""Finite model of one WAL, three Write transactions and two prefix barriers.

This models a healthy store and suffix loss on host crash. Reservations are
FIFO, a file operation has one owner, and publication/ACK may follow later.
A atomically sets x,y. B reads the published A and records that observation
as b. C writes independently. The markers never overwrite one another. Each
barrier captures the reservation frontier once. The disk lower bound changes
only at successful sync completion. This is a scheduler model, not an I/O test.
Run with standard Python 3: python3 prefix_oracle.py
"""
from collections import deque
from typing import NamedTuple


class State(NamedTuple):
    order: str = ""
    written: int = 0
    published: str = ""
    acked: str = ""
    targets: tuple = ()
    returned: int = 0
    disk: int = 0
    syncing: int = -1


def add(markers, transaction):
    return "".join(sorted(markers + transaction))


def recover(frames):
    keys = set()
    for tx in frames:
        keys.update({"A": ("x", "y"), "B": ("b",), "C": ("c",)}[tx])
    return keys


def successors(s):
    pending = [(i, t) for i, t in enumerate(s.targets) if not (s.returned >> i) & 1]
    if s.syncing < 0 and any(s.disk < t <= s.written for _, t in pending):
        yield f"start sync through {s.written}", s._replace(syncing=s.written)
    for tx in "ABC":
        if tx not in s.order and (tx != "B" or "A" in s.published):
            yield f"reserve {tx}", s._replace(order=s.order + tx)
        if tx in s.order[:s.written] and tx not in s.published:
            yield f"publish {tx}", s._replace(published=add(s.published, tx))
        if tx in s.published and tx not in s.acked:
            yield f"ACK {tx}", s._replace(acked=add(s.acked, tx))
    if s.syncing < 0 and s.written < len(s.order):
        yield f"write {s.order[s.written]}", s._replace(written=s.written + 1)
    if len(s.targets) < 2:
        k = len(s.order)
        name = "FG"[len(s.targets)]
        yield f"capture {name}={k}", s._replace(targets=s.targets + (k,))
    for i, target in pending:
        if target <= s.disk:
            yield f"return {'FG'[i]}", s._replace(returned=s.returned | (1 << i))
    if s.syncing >= 0:
        yield f"finish sync through {s.syncing}", s._replace(disk=s.syncing, syncing=-1)


def check_recovery(s):
    """Enumerate crash images independently of which barrier returns."""
    for cut in range(s.disk, s.written + 1):
        image = recover(s.order[:cut])
        if ("x" in image) != ("y" in image) or ("b" in image and "x" not in image):
            raise RuntimeError(f"atomicity/dependency violation at cut {cut}")
        for i, target in enumerate(s.targets):
            if (s.returned >> i) & 1:
                missing = recover(s.order[:target]) - image
                if missing:
                    return cut, sorted(missing)
    return None


def trace(parents, s):
    actions = []
    while parents[s] is not None:
        s, action = parents[s]
        actions.append(action)
    return " -> ".join(reversed(actions))


def main():
    initial = State()
    queue = deque([initial])
    parents = {initial: None}
    witnesses = {}
    edges = images = 0
    while queue:
        s = queue.popleft()
        failure = check_recovery(s)
        if failure:
            raise RuntimeError(f"legal model failed: {trace(parents, s)}, {failure}")
        images += s.written - s.disk + 1
        if "C" in s.acked and "A" not in s.acked and s.order.startswith("AC"):
            witnesses.setdefault("independent ACK overtakes A", s)
        if "B" in s.acked and "A" not in s.acked:
            witnesses.setdefault("B observes published A before A ACK", s)
        if len(s.targets) == 2 and s.returned == 0 and s.syncing >= 0:
            f, g = s.targets
            if s.disk < f < g <= s.syncing:
                witnesses.setdefault("one in-flight sync covers unequal targets", s)
            if s.disk < f <= s.syncing < g:
                # Mutant: complete the current sync and ACK every waiting barrier.
                # The image checker sees key values, independently of its wake rule.
                bad = s._replace(disk=s.syncing, syncing=-1, returned=3)
                failure = check_recovery(bad)
                if failure is None:
                    raise RuntimeError("mutant unexpectedly preserved both targets")
                witnesses.setdefault("incorrectly ACKing both barriers", s)
        for action, nxt in successors(s):
            edges += 1
            if nxt not in parents:
                parents[nxt] = (s, action)
                queue.append(nxt)
    if len(witnesses) != 4:
        raise RuntimeError(f"missing coverage: {list(witnesses)}")
    print(f"PASS: {len(parents)} reachable states, {edges} transitions, "
          f"{images} state/crash-cut pairs")
    for title, s in witnesses.items():
        print(f"{title}: {trace(parents, s)}")
        if title.startswith("one in-flight"):
            for action in [f"finish sync through {s.syncing}", "return F", "return G"]:
                s = dict(successors(s))[action]
                if check_recovery(s):
                    raise RuntimeError("legal sharing lost a promised key")
                print(f"  {action}")
        if title.startswith("incorrectly"):
            bad = s._replace(disk=s.syncing, syncing=-1, returned=3)
            cut, missing = check_recovery(bad)
            print(f"  finish sync -> FAULTY ACK F,G -> crash at cut {cut} "
                  f"-> recovered {sorted(recover(s.order[:cut]))}, missing {missing}")


if __name__ == "__main__":
    main()
