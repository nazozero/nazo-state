#!/usr/bin/env python3
"""Finite future-installation closure check, NOT an implemented MCAS protocol.

Two physical targets, three already-protected helpers, one descriptor decision,
two cleanup steps, and reclamation. Helper acquisition/weak memory are assumed.
"""
from collections import deque
from dataclasses import dataclass, replace
from hashlib import sha256
import argparse
import json
from pathlib import Path


@dataclass(frozen=True)
class State:
    words: tuple = ("X0", "X1")
    helpers: tuple = (0, 0, 0)
    decision: str = "undecided"
    closed: tuple = (False, False)
    freed: bool = False


def at(items, i, value):
    result = list(items)
    result[i] = value
    return tuple(result)


def value(word, decision):
    if word.startswith("D"):
        return int(decision == "committed")
    if word.startswith("N"):
        return 1
    if word.startswith("O"):
        return 2
    return 0


def successors(s, variant):
    if s.freed:
        return
    for helper, target in enumerate((0, 1, 0)):
        pc = s.helpers[helper]
        if pc == 0:
            newpc = 1 if s.decision == "undecided" else 3
            yield f"H{helper} reads decision {s.decision}", replace(s, helpers=at(s.helpers, helper, newpc))
        elif pc == 1:
            success = s.words[target] == f"X{target}"
            words = at(s.words, target, f"D{target}") if success else s.words
            yield f"H{helper} delayed CAS X{target}->D{target} {'succeeds' if success else 'fails'}", replace(s, words=words, helpers=at(s.helpers, helper, 2))
        elif pc == 2:
            yield f"H{helper} releases descriptor permission", replace(s, helpers=at(s.helpers, helper, 3))
    if s.decision == "undecided":
        yield "descriptor aborts", replace(s, decision="aborted")
        if s.words == ("D0", "D1"):
            yield "descriptor commits", replace(s, decision="committed")
    else:
        for target in range(2):
            if s.closed[target]:
                continue
            word = s.words[target]
            new = word
            if variant == "fresh_all" and word in (f"X{target}", f"D{target}"):
                new = f"{'N' if s.decision == 'committed' else 'C'}{target}"
            elif variant == "installed_only" and word == f"D{target}":
                new = f"{'N' if s.decision == 'committed' else 'C'}{target}"
            elif variant == "restore_expected" and word == f"D{target}":
                new = f"N{target}" if s.decision == "committed" else f"X{target}"
            elif variant == "restore_expected" and word == f"X{target}":
                # Preserve the good untouched-target rule so this negative
                # specifically requires restoring an installed old identity.
                new = f"C{target}"
            assert value(word, s.decision) == value(new, s.decision), "cleanup must preserve logical payload"
            yield f"cleanup/certify target {target}: {word}->{new}", replace(s, words=at(s.words, target, new), closed=at(s.closed, target, True))
    # One independent operation may consume a plain identity. It owns its own
    # native transition; this model does not assign its death to our descriptor.
    for target, word in enumerate(s.words):
        if word[0] in "XCN":
            yield f"independent writer advances target {target} {word}->O{target}", replace(s, words=at(s.words, target, f"O{target}"))
    if all(s.closed) and s.helpers == (3, 3, 3):
        yield "reclaimer frees descriptor after helper permissions end", replace(s, freed=True)


def explore(variant):
    initial = State()
    queue, parents = deque([initial]), {initial: None}
    edges, final = 0, 0
    while queue:
        s = queue.popleft()
        if s.freed:
            final += 1
            if any(w.startswith("D") for w in s.words):
                trace = []
                end = s
                while parents[s] is not None:
                    s, event = parents[s]
                    trace.append(event)
                return {"variant": variant, "error": "freed descriptor remains reachable from a target", "words_after_free": end.words, "visited_before_witness": len(parents), "witness": trace[::-1]}
        for event, new in successors(s, variant):
            edges += 1
            if new not in parents:
                parents[new] = (s, event)
                queue.append(new)
    return {"variant": variant, "states": len(parents), "transitions": edges, "reclaimed_terminal_states": final, "violations": 0}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    good = explore("fresh_all")
    bad = [explore(v) for v in ("installed_only", "restore_expected")]
    assert good["violations"] == 0 and all("error" in row for row in bad)
    result = {"scope": "one descriptor, two targets, three prevalidated helper permissions, SC actions, no address reuse; not a full MCAS/native/HP model", "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(), "positive": good, "negative": bad}
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
