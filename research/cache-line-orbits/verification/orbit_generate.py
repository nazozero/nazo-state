#!/usr/bin/env python3
"""Compile the inherited 79-state family into immutable machine-sized plans.

Discovery is not repeated. Inputs are the frozen Issue #26 family. This program
is a compiler for that explicit family, not the independent acceptance checker.
"""
from pathlib import Path
import hashlib
import json

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "orbit_family.json"
ROOT = HERE.parent
FAMILY = json.loads(SOURCE.read_text())["family"]
PAIRS = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]


def signature(q, occupied):
    return 729 * occupied + sum(
        ((q[i] < q[j]) + 2 * (q[i] > q[j])) * 3**p
        for p, (i, j) in enumerate(PAIRS)
    )


def normalized(keys):
    distinct = sorted({key[0] for key in keys if key is not None})
    return [(-1 if key is None else 2 * distinct.index(key[0]) + key[1]) for key in keys]


def make_plan(old, inserted=None, deleted=None):
    survivor = [key if i != deleted else None for i, key in enumerate(old)]
    target = [key for key in survivor if key is not None]
    if inserted is not None:
        assert inserted not in target
        target.append(inserted)
    ranks = sorted({key[0] for key in target})
    ids = [(-1 if key is None else 2 * ranks.index(key[0]) + key[1]) for key in survivor]
    new_id = None if inserted is None else 2 * ranks.index(inserted[0]) + inserted[1]
    required = {2 * ranks.index(key[0]) + key[1] for key in target}
    candidates = []
    for row in FAMILY:
        if {x for x in row if x >= 0} != required:
            continue
        source = [-1 if x < 0 else 4 if x == new_id else ids.index(x) for x in row]
        changed = [(src, dst) for dst, src in enumerate(source) if 0 <= src < 4 and src != dst]
        if len(changed) > 2:
            continue
        empty = {i for i, key in enumerate(survivor) if key is None}
        ordered = []
        pending = list(changed)
        while pending:
            ready = next(((src, dst) for src, dst in pending if dst in empty), None)
            if ready is None:
                break
            src, dst = ready
            ordered.append(ready)
            pending.remove(ready)
            empty.remove(dst)
            empty.add(src)
        if pending:
            continue
        new_slot = source.index(4) if inserted is not None else 0
        plan = 0x8000 | len(ordered) | (new_slot << 10)
        for i, (src, dst) in enumerate(ordered):
            plan |= (src | (dst << 2)) << (2 + 4 * i)
        candidates.append((len(changed), row, plan))
    assert candidates, (old, inserted, deleted)
    return min(candidates)[2]


def compile_tables():
    decoder = {}
    plans = []
    for state, row in enumerate(FAMILY):
        occupied = sum((x >= 0) << i for i, x in enumerate(row))
        homes = sum((x & 1) << i for i, x in enumerate(row) if x >= 0)
        for offset in (0, 1):
            q = [0 if x < 0 else x // 2 + offset for x in row]
            index = signature(q, occupied)
            value = state | (homes << 8)
            assert index not in decoder or decoder[index] == value
            decoder[index] = value
        old = [None if x < 0 else (2 * (x // 2) + 1, x & 1) for x in row]
        out = [0] * 20
        distinct = {key[0] for key in old if key is not None}
        if occupied.bit_count() < 4:
            for q in range(2 * len(distinct) + 1):
                for home in (0, 1):
                    if (q, home) in old:
                        continue
                    less = sum(key is not None and key[0] < q for key in old)
                    equal = any(key is not None and key[0] == q for key in old)
                    action = 4 * less + 2 * equal + home
                    plan = make_plan(old, (q, home))
                    assert out[action] in (0, plan)
                    out[action] = plan
        for slot, key in enumerate(old):
            if key is not None:
                out[16 + slot] = make_plan(old, deleted=slot)
        plans.append(out)
    return decoder, plans


def compile_read_candidates():
    offsets = []
    total = 0
    for mask in range(16):
        offsets.append(total)
        count = mask.bit_count()
        total += 3 ** (count * (count - 1) // 2)
    assert total == 860
    compact = {}
    planes = [0] * 64
    plane_domain = [0] * 64
    assignments = {}
    for state, row in enumerate(FAMILY):
        occupied = sum((x >= 0) << i for i, x in enumerate(row))
        q = [0 if x < 0 else x // 2 for x in row]
        homes = sum((x & 1) << i for i, x in enumerate(row) if x >= 0)
        live_pairs = [(i, j) for i, j in PAIRS if row[i] >= 0 and row[j] >= 0]
        signature = offsets[occupied] + sum(
            ((q[i] < q[j]) + 2 * (q[i] > q[j])) * 3**p
            for p, (i, j) in enumerate(live_pairs)
        )
        word = state | (homes << 8)
        assert signature not in compact or compact[signature] == word
        compact[signature] = word
        live_residues = [q[i] for i in range(4) if row[i] >= 0]
        if len(set(live_residues)) != len(live_residues):
            continue
        meaningful = sum((row[i] >= 0 and row[j] >= 0) << p for p, (i, j) in enumerate(PAIRS))
        bits = sum((q[i] < q[j]) << p for p, (i, j) in enumerate(PAIRS)) & meaningful
        # Don't-care completion: comparisons involving empty slots cannot affect
        # a live owner's home. This works even if empty residue bytes are stale.
        for completion in range(64):
            if completion & meaningful != bits:
                continue
            for slot in range(4):
                if row[slot] < 0:
                    continue
                index = occupied * 4 + slot
                home = (homes >> slot) & 1
                key = (index, completion)
                assert key not in assignments or assignments[key] == home
                assignments[key] = home
                plane_domain[index] |= 1 << completion
                if home:
                    planes[index] |= 1 << completion
    return offsets, compact, planes, plane_domain


def main():
    decoder, plans = compile_tables()
    offsets, compact, planes, plane_domain = compile_read_candidates()
    data = {
        "family_sha256": hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
        "decoder": sorted(decoder.items()),
        "plans": plans,
        "compact_offsets": offsets,
        "compact_decoder": sorted(compact.items()),
        "query_planes": planes,
        "query_plane_domain": plane_domain,
    }
    (HERE / "orbit_plans.json").write_text(json.dumps(data, separators=(",", ":")) + "\n")
    lines = [
        "// Generated by ../../verification/orbit_generate.py from the pinned Issue #26 family.",
        "// Immutable tables only: no per-cell selector, origin bits, or planner allocation.",
        "pub(super) static FAMILY: [[i8; 4]; 79] = [",
        *[f"    {row}," for row in FAMILY],
        "];",
        "const fn decoder() -> [u16; 16 * 729] {",
        "    let mut out = [u16::MAX; 16 * 729];",
        *[f"    out[{index}] = {value};" for index, value in sorted(decoder.items())],
        "    out",
        "}",
        "pub(super) static DECODER: [u16; 16 * 729] = decoder();",
        "pub(super) static PLANS: [[u16; 20]; 79] = [",
        *[f"    {row}," for row in plans],
        "];",
        "const fn compact_decoder() -> [u16; 860] {",
        "    let mut out = [u16::MAX; 860];",
        *[f"    out[{index}] = {value};" for index, value in sorted(compact.items())],
        "    out",
        "}",
        "pub(super) static COMPACT_DECODER: [u16; 860] = compact_decoder();",
        "pub(super) static QUERY_PLANES: [u64; 64] = [",
        *[f"    {word}," for word in planes],
        "];",
    ]
    target = ROOT / "prototype/src/orbit_tables.rs"
    target.write_text("\n".join(lines) + "\n")
    print(json.dumps({
        "family_states": len(FAMILY), "decoder_signatures": len(decoder),
        "decoder_bytes": 16 * 729 * 2, "plan_bytes": 79 * 20 * 2,
        "compact_decoder_bytes": 1720, "query_plane_bytes": 512,
        "rust_sha256": hashlib.sha256(target.read_bytes()).hexdigest(),
    }))


if __name__ == "__main__":
    main()
