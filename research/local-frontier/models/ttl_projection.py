#!/usr/bin/env python3
"""Finite TTL interpretation model; allocation lifetime is deliberately separate."""
from collections import deque
from dataclasses import dataclass, replace
from hashlib import sha256
import argparse
import json
from pathlib import Path


@dataclass(frozen=True)
class State:
    now: int = 0
    current: str = "A"
    lookup: bool = True
    pc: int = 0
    selected: str = ""
    result: str = ""
    history: frozenset = frozenset({"A"})


def visible(current, now):
    return "absent" if current == "A" and now >= 2 else current


def model(early_clock):
    initial = State()
    queue, parents = deque([initial]), {initial: None}
    edges, terminal = 0, 0
    while queue:
        s = queue.popleft()
        if s.pc == 4:
            terminal += 1
            if s.result not in s.history:
                trace = []
                end = s
                while parents[s] is not None:
                    old, event = parents[s]
                    trace.append(event)
                    s = old
                return {"variant": "clock_during_lookup" if early_clock else "clock_after_projection", "states_until_witness": len(parents), "violation": "returned result never existed during invocation", "result": end.result, "visible_history": sorted(end.history), "witness": trace[::-1]}
            continue
        options = []
        if s.now < 2:
            options.append((f"clock advances to {s.now + 1}", replace(s, now=s.now + 1)))
        if not s.lookup and s.current == "A":
            options.append((f"writer replaces A with non-expiring B at time {s.now}", replace(s, current="B")))
        if s.pc == 0:
            options.append((f"reader selects {s.current} under LOOKUP", replace(s, pc=1, selected=s.current)))
        elif (s.pc == 1 and early_clock) or (s.pc == 2 and not early_clock):
            value = visible(s.selected, s.now)
            options.append((f"reader tests selected deadline at time {s.now}: {value}", replace(s, pc=s.pc + 1, result=value)))
        elif (s.pc == 2 and early_clock) or (s.pc == 1 and not early_clock):
            options.append(("reader projects, ending directory permission", replace(s, pc=s.pc + 1, lookup=False)))
        elif s.pc == 3:
            options.append((f"reader returns {s.result}", replace(s, pc=4)))
        for event, new in options:
            edges += 1
            new = replace(new, history=new.history | {visible(new.current, new.now)})
            if new not in parents:
                parents[new] = (s, event)
                queue.append(new)
    return {"variant": "clock_during_lookup" if early_clock else "clock_after_projection", "states": len(parents), "transitions": edges, "terminal_states": terminal, "violations": 0}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    good, bad = model(True), model(False)
    assert good["violations"] == 0 and "violation" in bad
    result = {"scope": "one already admitted reader, one replacement, discrete monotonic times 0/1/2, old deadline 2", "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(), "positive": good, "negative": bad}
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
