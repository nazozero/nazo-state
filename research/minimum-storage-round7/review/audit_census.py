#!/usr/bin/env python3
"""Root-authored independent raw-counter audit; no benchmark execution."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
C = ROOT / "results/c2-logical-and-allocation"
sha = lambda b: hashlib.sha256(b).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="Verify original census ELF bytes when available")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    m = json.loads((C / "manifest.json").read_text())
    saved = json.loads((C / "observations.json").read_text())
    assert m["accepted"] and m["status"] == "complete"
    assert len(m["runs"]) == 31 and len(saved) == 311
    assert sha((C / "raw.tar.gz").read_bytes()) == m["raw_sha256"]
    for path, digest in m["source_sha256"].items():
        frozen = subprocess.check_output(["git", "show", f"{m['source']}:{path}"], cwd=REPO)
        assert sha(frozen) == digest == sha((REPO / path).read_bytes())
    if args.binary is not None:
        assert sha(args.binary.read_bytes()) == m["binary_sha256"]
    reconstituted = []
    indexed = {}
    totals = dict(created=0, destroyed=0, allocations=0, deallocations=0)
    with tarfile.open(C / "raw.tar.gz", "r:gz") as archive:
        assert len(archive.getnames()) == 62
        for run in m["runs"]:
            context = run["context"]
            stdout = archive.extractfile(run["name"] + ".stdout").read()
            stderr = archive.extractfile(run["name"] + ".stderr").read()
            assert not stderr and run["exit_code"] == 0
            assert sha(stdout) == run["stdout_sha256"] and sha(stderr) == run["stderr_sha256"]
            rows = [json.loads(line) for line in stdout.splitlines()]
            reconstituted += [dict(context=context, row=row) for row in rows]
            obs = {r["observation"]["phase"]: r["observation"] for r in rows}
            indexed[(context["mode"], context["key"], context["value"], context["scenario"])] = obs
            final = obs["destroy"]["counts"]
            assert final["requested_live_bytes"] == 0
            assert final["allocated_bytes"] == final["freed_bytes"]
            assert final["values_created"] == final["values_destroyed"]
            assert final["allocations"] == final["deallocations"]
            assert final["reallocations"] == 0
            assert final["key_hash_calls"] == final["hasher_finish_calls"]
            for key, field in [("created", "values_created"), ("destroyed", "values_destroyed"), ("allocations", "allocations"), ("deallocations", "deallocations")]:
                totals[key] += final[field]
    assert saved == reconstituted
    def delta(obs, before, after, field):
        return obs[after]["counts"][field] - obs[before]["counts"][field]
    mechanisms = []
    for key, size in [("bytes64", 64), ("bytes256", 256)]:
        reuse = indexed[("cached-filter", key, "u64", "lifecycle")]
        recalc = indexed[("recompute-filter", key, "u64", "lifecycle")]
        for phase, a in reuse.items():
            b = recalc[phase]
            for field in ["resident", "capacity", "record_bytes", "table_requested_bytes"]:
                assert a[field] == b[field]
            for field in ["key_eq_calls", "allocations", "reallocations", "deallocations", "allocated_bytes", "freed_bytes", "requested_live_bytes", "requested_peak_bytes", "values_created", "values_destroyed"]:
                assert a["counts"][field] == b["counts"][field]
        a, b = reuse["destroy"]["counts"], recalc["destroy"]["counts"]
        saved_hashes = b["key_hash_calls"] - a["key_hash_calls"]
        assert saved_hashes == 26108
        assert b["hash_input_bytes"] - a["hash_input_bytes"] == saved_hashes * (size + 8)
        for obs in [reuse, recalc]:
            assert delta(obs, "build-from-empty", "hit", "key_hash_calls") == 4096
            assert delta(obs, "hit", "miss", "key_hash_calls") == 4096
        mechanisms.append(dict(key=key, hashes_reuse=a["key_hash_calls"], hashes_recompute=b["key_hash_calls"], resident_hashes_removed=saved_hashes, hasher_input_bytes_removed=saved_hashes * (size + 8)))
    for mode in ["direct", "lean", "cached-eq", "cached-filter", "recompute-filter", "lazy"]:
        obs = indexed[(mode, "bytes64", "u64", "full-capacity")]
        phases = list(obs)
        fill, first = obs[phases[1]], obs[phases[2]]
        assert fill["capacity"] == 56
        assert first["capacity"] == (56 if mode == "lazy" else 112)
        expected_hashes = 57 if mode in {"direct", "lean", "recompute-filter"} else 1
        assert first["counts"]["key_hash_calls"] - fill["counts"]["key_hash_calls"] == expected_hashes
    for mode in ["direct", "cached-eq", "cached-filter"]:
        obs = indexed[(mode, "bytes64", "u64", "collision")]
        assert delta(obs, "empty", "build-from-empty", "key_eq_calls") == 128 * 127 // 2
        assert delta(obs, "build-from-empty", "hit", "key_eq_calls") == 128 * 129 // 2
        assert delta(obs, "hit", "miss", "key_eq_calls") == 128 * 128
    a = indexed[("baseline", "bytes64", "owned64", "lifecycle")]
    b = indexed[("baseline-filter", "bytes64", "owned64", "lifecycle")]
    for phase in a:
        for field in ["allocations", "deallocations", "allocated_bytes", "freed_bytes", "requested_live_bytes", "requested_peak_bytes", "values_created", "values_destroyed"]:
            assert a[phase]["counts"][field] == b[phase]["counts"][field]
    receipt = dict(passed=True, author="root; separate from census implementation author",
                   source=m["source"], processes=31, observations=311, streams=62,
                   source_files=len(m["source_sha256"]), totals=totals, mechanisms=mechanisms,
                   raw_sha256=m["raw_sha256"], observations_sha256=sha((C / "observations.json").read_bytes()),
                   script_sha256=sha(Path(__file__).read_bytes()),
                   binary_verified=args.binary is not None,
                   recorded_binary_sha256=m["binary_sha256"],
                   limits="Logical counters and requested allocation lifecycle, not PMU or timing attribution; independent sequential census trace.")
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))


if __name__ == "__main__":
    main()
