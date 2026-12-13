"""Read-only independent replay of H24/H25; never starts a workload.

Input is the exact j24/j25 directories from H evidence f46e52b7.
Archive framing retains original JSON bytes: verify before parsing.
"""
import collections
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import sys

MED = statistics.median
METRICS = ("qps", "cpu", "p99", "p999", "pss", "anon")
FIELDS = ("surface", "op", "n", "size", "p", "burst", "gap_us", "work")


def unpack(path):
    meta = json.loads(path.read_text())
    original = collections.defaultdict(list)
    for line in gzip.decompress(path.with_suffix(".jsonl.gz").read_bytes()).splitlines():
        head, data = line.split(b',"data":', 1)
        name = json.loads(head + b"}")["from"]
        assert name in meta["original"]
        assert not Path(name).is_absolute() and ".." not in Path(name).parts
        original[name].append(data[:-1] + b"\n")
    assert original.keys() == meta["original"].keys()
    for name, lines in original.items():
        identity = meta["original"][name]
        assert len(lines) == identity["rows"], name
        assert hashlib.sha256(b"".join(lines)).hexdigest() == identity["sha256"], name
    return meta, {name: [json.loads(x) for x in rows] for name, rows in original.items()}


def stats(rows, candidate):
    groups = collections.defaultdict(dict)
    for row in rows:
        assert abs(row["qps"] - row["work"] * 1e9 / row["ns"]) < 1.01
        assert 0 < row["p50"] <= row["p99"] <= row["p999"] and row["cpu"] > 0
        if "burst" in row:
            assert row["work"] == row["batches"] * row["burst"] * row["n"]
        elif "batches" in row:
            assert row["work"] == row["batches"] * 16 * row["n"]
        cell = tuple(row.get(k) for k in FIELDS)
        pair = row["arm"], row["r"]
        assert pair not in groups[cell]
        groups[cell][pair] = row
    result = []
    for key, cell in sorted(groups.items(), key=lambda kv: str(kv[0])):
        arms = {a for a, _ in cell}
        assert {"anchor", "self", candidate} <= arms
        assert cell.keys() == {(a, r) for a in arms for r in range(6)}
        item = {"cell": dict(zip(FIELDS, key)), "metrics": {}}
        for metric in METRICS:
            values = {a: [cell[a, r][metric] for r in range(6)] for a in arms}
            assert min(values["anchor"]) > 0
            diffs = [100 * (b / a - 1) for a, b in zip(values["anchor"], values[candidate])]
            aa = [100 * (b / a - 1) for a, b in zip(values["anchor"], values["self"])]
            item["metrics"][metric] = {
                "baseline_median": MED(values["anchor"]),
                "candidate_median": MED(values[candidate]),
                "paired_pct": MED(diffs), "round_pct": diffs,
                "favorable": sum(x > 0 if metric == "qps" else x < 0 for x in diffs),
                "adverse": sum(x < 0 if metric == "qps" else x > 0 for x in diffs),
                "aa_pct": MED(aa), "aa_abs_pct": MED(map(abs, aa)),
            }
        item["pss_nonanon_median"] = {
            a: MED(cell[a, r]["pss"] - cell[a, r]["anon"] for r in range(6))
            for a in ("anchor", candidate)
        }
        result.append(item)
    return result


def verify_receipts(meta, candidate):
    receipts = meta["receipts"]
    ids = {}
    for line in receipts["links.txt"]["lines"]:
        fields = line.split()
        if len(fields) == 2 and len(fields[0]) == 64:
            ids[fields[1]] = fields[0]
    assert ids["tcp/bin/anchor"] == ids["tcp/bin/self"]
    # H25's embedded alias is inherited by its scripts; H24 explicitly records it.
    embedded_alias_explicit = "bin/sessions-self-builtin" in ids
    if embedded_alias_explicit:
        assert ids["bin/sessions-anchor-builtin"] == ids["bin/sessions-self-builtin"]
    expected = {
        "stable": ["75e65c80a9044fedb91ba505484113e3cbda616c", "0c7bfa4fe1e33f82e7f5501cbaed55262a96ada6"],
        "solo": ["a4387d5361a698272c43b8545a69048b13a14a55", "b0f3c896e7505aeb78104db0412096f85a4224fe"],
    }
    assert receipts[candidate + ".tree"]["lines"][0].split()[1:3] == expected[candidate]
    return {"tcp_same_elf_recorded": True, "embedded_alias_hash_explicit": embedded_alias_explicit,
            "candidate_tree": receipts[candidate + ".tree"]["lines"],
            "candidate_elf_receipt": receipts[candidate + ".id"]["lines"],
            "large_elf_bytes_rehashed_by_A": False}


def run(root, destination):
    out = {"source": "f46e52b70f42342ce9692362e62e5feb3ac2c781", "groups": {}}
    for directory, candidate in (("j24", "stable"), ("j25", "solo")):
        for path in sorted((root / directory / "raw").glob("*.json")):
            meta, rows = unpack(path)
            panels = {name: stats(rows[name], candidate) for name in
                      ("service.jsonl", "short.jsonl", "large.jsonl", "cadence.jsonl") if name in rows}
            group = {"identity": verify_receipts(meta, candidate), "panels": panels,
                     "archive_sha256": hashlib.sha256(path.with_suffix(".jsonl.gz").read_bytes()).hexdigest(),
                     "metadata_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                     "verified_rows": sum(map(len, rows.values())),
                     "timed_windows": sum(len(rows[name]) for name in panels),
                     "control_rows": {name: data for name, data in rows.items() if name not in panels}}
            out["groups"][path.stem] = group
            for panel, cells in panels.items():
                print(path.stem, panel, len(cells), {
                    m: {"paired_cell_median": round(MED(c["metrics"][m]["paired_pct"] for c in cells), 3),
                        "favorable": sum(c["metrics"][m]["favorable"] for c in cells)} for m in METRICS})
    destination.write_text(json.dumps(out, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]))
