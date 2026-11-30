#!/usr/bin/env python3
"""Verify F_HANDOFF's printed performance claims against the independent raw audit."""
import datetime
from decimal import Decimal
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re

HERE = Path(__file__).resolve().parents[1]
AUDIT = HERE / "audit"
os.sched_setaffinity(0, {0})
with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    evidence_bytes = (AUDIT / "FINAL_NUMERIC_REVIEW.json").read_bytes()
    evidence = json.loads(evidence_bytes)
    assert evidence["final_audit_accepted"]
    handoff_bytes = (HERE / "F_HANDOFF.md").read_bytes()
    handoff = handoff_bytes.decode()
    comparisons = {(c["case"], c["numerator"], c["denominator"], c["metric"]): c
                   for c in evidence["comparisons"]}
    checks = []
    def metric(case, name, denominator="f8"):
        c = comparisons[case, "candidate", denominator, name]
        assert c["complete_three"]
        return c
    def number(printed, value, label):
        shown = Decimal(printed)
        tolerance = abs(Decimal(1).scaleb(shown.as_tuple().exponent)) / 2
        error = abs(Decimal(str(value)) - shown)
        checks.append(dict(label=label, printed=printed, independent_exact=value,
                           half_last_printed_unit=str(tolerance), passed=error <= tolerance))
    aliases = {
        "普通 bytes mixed50，1 worker": "ordinary-mixed50-1",
        "普通 bytes mixed20，8 workers": "ordinary-mixed20-8",
        "Vec64 双键热点写＋普通读": "point-pair-vec64-hot",
        "Vec64 不同键共享同一对分片": "point-pair-vec64-shard",
        "Vec64 完全分离分片": "point-pair-vec64-disjoint",
        "Scalar 全 256 分片写＋普通读": "point-all256-scalar",
    }
    columns = ["throughput", "cpu_ns_op", "read_p999_ns", "write_p99_ns", "write_p999_ns"]
    observed = set()
    for line in handoff.splitlines():
        if not line.startswith("|"):
            continue
        cells = [v.strip() for v in line.strip("|").split("|")]
        if cells[0] not in aliases:
            continue
        case = aliases[cells[0]]
        assert case not in observed and len(cells) == 6
        observed.add(case)
        for name, printed in zip(columns, cells[1:]):
            number(printed, metric(case, name)["three_repeat_median"], case + "/" + name)
    assert observed == set(aliases.values())
    # These prose ranges are independently matched to the named ordinary controls.
    for pattern, case in [
        (r"普通 mixed20 的吞吐范围为 \*\*([\d.]+)–([\d.]+)×\*\*", "ordinary-mixed20-8"),
        (r"纯读为\s*\*\*([\d.]+)–([\d.]+)×\*\*", "ordinary-read-8"),
    ]:
        match = re.search(pattern, handoff)
        assert match is not None, pattern
        c = metric(case, "throughput")
        number(match[1], c["minimum"], case + "/throughput/minimum")
        number(match[2], c["maximum"], case + "/throughput/maximum")
    for pattern, case in [
        (r"新候选/逆序的热点普通读双键场景吞吐 \*\*([\d.]+)×\*\*、CPU/op \*\*([\d.]+)×\*\*", "point-pair-vec64-hot"),
        (r"全 256 场景\s*吞吐 \*\*([\d.]+)×\*\*、CPU/op \*\*([\d.]+)×\*\*", "point-all256-scalar"),
    ]:
        match = re.search(pattern, handoff)
        assert match is not None, pattern
        for printed, name in zip(match.groups(), ["throughput", "cpu_ns_op"]):
            number(printed, metric(case, name, "reverse")["three_repeat_median"], case + "/candidate-reverse/" + name)
    for case, name in [("ordinary-mixed50-1", "read_p999_ns"), ("ordinary-mixed50-1", "write_p999_ns"),
                       ("point-all256-scalar", "cpu_ns_op"), ("point-all256-scalar", "write_p99_ns")]:
        c = metric(case, name)
        checks.append(dict(label=case + "/" + name + "/all-three-adverse",
                           paired_ratios=[p["ratio"] for p in c["pairs"]],
                           passed=c["three_repeat_adverse"]))
    # No benchmark/test claims are inferred from performance arithmetic alone.
    result = dict(schema="p9-handoff-printed-numeric-v1", all_passed=all(c["passed"] for c in checks),
                  checked_claims=len(checks), rounded_numeric_values=38, three_repeat_direction_claims=4,
                  scope="Performance table and range/reverse/direction prose only; correctness, native owner counts and diagnostic counts are separate gates.",
                  checks=checks, handoff_sha256=hashlib.sha256(handoff_bytes).hexdigest(),
                  independent_raw_audit_sha256=hashlib.sha256(evidence_bytes).hexdigest(),
                  reviewer_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  reviewed_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  cpu_set=sorted(os.sched_getaffinity(0)), shared_lock="/tmp/nazo-state-round5-timing.lock")
    (AUDIT / "HANDOFF_NUMERIC_REVIEW.json").write_text(json.dumps(result, indent=2) + "\n")
    (AUDIT / "HANDOFF_NUMERIC_REVIEW.md").write_text(
        "# Independent F handoff printed-number review\n\n"
        f"Passed: **{result['all_passed']}**. Independently checked 38 printed performance values "
        "and four all-three-adverse statements against FINAL_NUMERIC_REVIEW.json, which was recomputed from original receipts and histograms.\n\n"
        "All six candidate/F8 table rows, both ordinary-control throughput ranges, the two candidate/reverse throughput/CPU pairs, "
        "and the ordinary single-worker mixed50 P99.9 plus all256 CPU/write-P99 direction claims match. "
        "Rounding is admitted only within half a unit of the last printed decimal place.\n\n"
        "Correctness-test counts, native-owner counts and diagnostic runs belong to separate reviews; this arithmetic pass does not imply them.\n\n"
        f"F_HANDOFF SHA-256: `{result['handoff_sha256']}`.\n\n"
        f"Independent raw audit SHA-256: `{result['independent_raw_audit_sha256']}`.\n")
    fcntl.flock(lock, fcntl.LOCK_UN)
print(json.dumps({k: result[k] for k in ("all_passed", "checked_claims", "rounded_numeric_values", "three_repeat_direction_claims")}))
raise SystemExit(0 if result["all_passed"] else 1)
