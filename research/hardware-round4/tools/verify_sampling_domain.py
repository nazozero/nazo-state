#!/usr/bin/env python3
"""Independent deterministic workload/sampling audit; no timing measurements.

The old selector reuses workload low bits, so sample_every >= 8 implies that
every sampled layout lookup is a miss. Replay the old formula and the declared
new hash domain on fixed request streams, keeping all counts and source hashes.
This checks selection, not the distribution of measured service times, and
does not establish statistical independence for arbitrary future workloads.
"""
import hashlib
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]
MASK = (1 << 64) - 1
BASE_SEED = 1312905807
OPERATIONS = 262144
RATE = 64


def mix64(value):
    value ^= value >> 30
    value = value * 0xBF58476D1CE4E5B9 & MASK
    value ^= value >> 27
    value = value * 0x94D049BB133111EB & MASK
    return value ^ (value >> 31)


def source_hash(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    lib = ROOT / "harness/src/lib.rs"
    text = lib.read_text()
    salt_match = re.search(r"const SAMPLING_SALT: u64 = (0x[0-9a-fA-F_]+);", text)
    assert salt_match, "the declared sampling domain must remain explicit"
    salt = int(salt_match[1].replace("_", ""), 16)
    compact = " ".join(text.split())
    assert "mix64(index as u64 ^ seed ^ SAMPLING_SALT)" in compact
    assert "let sampled = sample_decision(i, cfg.seed, cfg.sample_every);" in compact
    parallel = ROOT / "harness/src/seals/parallel.rs"
    assert "crate::sample_decision(i, cfg.seed, cfg.sample_every)" in parallel.read_text()
    rows = []
    for seed in range(BASE_SEED, BASE_SEED + 3):
        counts = {name: {"samples": 0, "misses": 0, "key_low_six_bits": set()}
                  for name in ("old_reused_domain", "new_separate_domain")}
        all_misses = 0
        for index in range(OPERATIONS):
            work = mix64(index ^ seed)
            miss = work & 7 == 0
            all_misses += miss
            decisions = {"old_reused_domain": work & (RATE - 1) == 0,
                         "new_separate_domain": mix64(index ^ seed ^ salt) & (RATE - 1) == 0}
            for name, chosen in decisions.items():
                if chosen:
                    bucket = counts[name]
                    bucket["samples"] += 1
                    bucket["misses"] += miss
                    # Native/hot/readers key routing uses work % n; with n a
                    # multiple of 64 this is exactly the key's low six bits.
                    bucket["key_low_six_bits"].add(work & 63)
        old = counts["old_reused_domain"]
        new = counts["new_separate_domain"]
        assert old["samples"] == old["misses"] > 0
        assert old["key_low_six_bits"] == {0}
        assert 0 < new["misses"] < new["samples"]
        assert len(new["key_low_six_bits"]) == 64
        for bucket in counts.values():
            bucket["miss_fraction"] = bucket["misses"] / bucket["samples"]
            bucket["distinct_key_low_six_bits"] = len(bucket.pop("key_low_six_bits"))
        rows.append({"workload_seed": seed, "operations": OPERATIONS,
                     "workload_misses": all_misses,
                     "workload_miss_fraction": all_misses / OPERATIONS,
                     "selectors": counts})
    result = {
        "schema_version": 1,
        "evidence_kind": "deterministic_selection_audit",
        "hardware_measurement": False,
        "rust_execution": False,
        "sampling_rate": RATE,
        "sampling_domain_salt_hex": hex(salt),
        "workload_domain": "mix64(index XOR workload_seed)",
        "new_sampling_domain": "mix64(index XOR workload_seed XOR sampling_domain_salt)",
        "source_sha256": source_hash(Path(__file__)),
        "checked_sources": {
            str(path.relative_to(ROOT)): source_hash(path) for path in [lib, parallel]
        },
        "rows": rows,
        "limits": [
            "Models the declared selector formula; does not execute Rust or time operations.",
            "No universal independence guarantee for arbitrary workload transformations.",
            "The three adjacent seeds permute the same aligned 2^18 input set; equal histograms are expected, not three independent statistical samples.",
            "sample_every=0 and sample_every=1 never had the conditional selection defect.",
            "No previous latency receipt was produced before the fix in this checkpoint.",
        ],
    }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
