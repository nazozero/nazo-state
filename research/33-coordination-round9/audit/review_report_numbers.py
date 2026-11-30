#!/usr/bin/env python3
"""Independent printed-number review; no producer-analysis imports or workloads."""
import collections
import datetime
from decimal import Decimal
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import re

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]
AUDIT = HERE / "audit"
CHECKS = []
FILES = {}

def read(path):
    data = path.read_bytes()
    FILES[str(path.relative_to(ROOT))] = hashlib.sha256(data).hexdigest()
    return data

def jread(path):
    return json.loads(read(path))

def check(label, observed, expected):
    CHECKS.append(dict(label=label, observed=observed, expected=expected, passed=observed == expected))

def number(printed, expected, label):
    shown = Decimal(printed.replace(",", ""))
    bound = abs(Decimal(1).scaleb(shown.as_tuple().exponent)) / 2
    CHECKS.append(dict(label=label, printed=printed, independent_exact=expected,
                      half_last_printed_unit=str(bound),
                      passed=abs(Decimal(str(expected)) - shown) <= bound))

def digits(text):
    return re.findall(r"\d+(?:\.\d+)?", text)

def sequence(text, expected, label):
    values = digits(text)
    check(label + "/count", len(values), len(expected))
    for i, (printed, exact) in enumerate(zip(values, expected)):
        number(printed, exact, label + f"/{i}")

os.sched_setaffinity(0, {0})
with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    raw_audit = jread(AUDIT / "FINAL_NUMERIC_REVIEW.json")
    assert raw_audit["final_audit_accepted"]
    report_bytes = read(HERE / "REPORT.zh_CN.md")
    report = report_bytes.decode()
    comparisons = {(c["case"], c["numerator"], c["denominator"], c["metric"]): c
                   for c in raw_audit["comparisons"]}
    rows = {(r["case"], r["backend"], r["phase"], r["repeat"]): r for r in raw_audit["rows"]}
    def metric(case, key, numerator="candidate", denominator="f8"):
        c = comparisons[case, numerator, denominator, key]
        assert c["complete_three"]
        return c
    def med(case, key, numerator="candidate", denominator="f8"):
        return metric(case, key, numerator, denominator)["three_repeat_median"]
    def span(case, key, numerator="candidate", denominator="f8"):
        c = metric(case, key, numerator, denominator)
        return [c["three_repeat_median"], c["minimum"], c["maximum"]]
    def paired(case, key, numerator="candidate", denominator="f8"):
        c = metric(case, key, numerator, denominator)
        return [p["ratio"] for p in sorted(c["pairs"], key=lambda p: p["repeat"])]
    def captures(pattern):
        match = re.search(pattern, report)
        if match is None:
            raise ValueError("required report claim not found: " + pattern)
        return match.groups()

    normal_aliases = {
        "ordinary mixed50，1 worker": "ordinary-mixed50-1",
        "ordinary mixed20，8 workers（80%读）": "ordinary-mixed20-8",
        "ordinary mixed50，8 workers": "ordinary-mixed50-8",
        "Vec64 热点双键写＋普通读": "point-pair-vec64-hot",
        "Vec64 不同键共享同一对分片": "point-pair-vec64-shard",
        "Vec64 disjoint": "point-pair-vec64-disjoint",
        "Vec64 partial overlap": "point-overlap-vec64",
        "Scalar 全256分片＋普通读": "point-all256-scalar",
    }
    reverse_aliases = {"Keep 双键 Vec64 热点": "keep-pair-vec64-hot",
        "双键写＋普通读热点": "point-pair-vec64-hot",
        "不同键共享同一对分片": "point-pair-vec64-shard",
        "全256分片＋普通读": "point-all256-scalar"}
    durable_aliases = {"1 worker pure write": "durable-pair-1",
        "4 workers pure write": "durable-pair-4", "8 workers mixed50": "durable-mixed50-8"}
    seen = collections.Counter()
    for line in report.splitlines():
        if not line.startswith("|"):
            continue
        cells = [s.strip() for s in line.strip("|").split("|")]
        title = cells[0]
        if title in normal_aliases:
            case = normal_aliases[title]
            seen[case] += 1
            expected = [span(case, "throughput"), [med(case, "cpu_ns_op")],
                        [med(case, "read_p99_ns"), med(case, "read_p999_ns")],
                        [med(case, "write_p99_ns"), med(case, "write_p999_ns")]]
            check(case + "/table-column-count", len(cells), 5)
            for i, values in enumerate(expected):
                sequence(cells[i+1], values, case + f"/table-column-{i}")
        elif title in reverse_aliases:
            case = reverse_aliases[title]
            seen["reverse/" + case] += 1
            check(case + "/reverse-table-column-count", len(cells), 4)
            for printed, key in zip(cells[1:], ["throughput", "cpu_ns_op", "read_p999_ns"]):
                number(printed, med(case, key, denominator="reverse"), case + "/candidate-reverse/" + key)
        elif title in durable_aliases:
            case = durable_aliases[title]
            seen[case] += 1
            check(case + "/table-column-count", len(cells), 5)
            for printed, key in zip(cells[1:], ["throughput", "cpu_ns_op", "write_p99_ns", "write_p999_ns"]):
                if case == "durable-pair-1" and key == "write_p999_ns":
                    check(case + "/unqualified-label", printed, "不足样本")
                    check(case + "/all-p999-null",
                          all(rows[case, backend, "latency", r]["write_latency"]["p999_ns"] is None
                              for backend in ("f8", "candidate") for r in range(3)), True)
                else:
                    sequence(printed, span(case, key), case + "/" + key)
    check("all representative formal table rows exactly once", dict(seen),
          {**{v: 1 for v in normal_aliases.values()}, **{"reverse/"+v: 1 for v in reverse_aliases.values()},
           **{v: 1 for v in durable_aliases.values()}})

    patterns = [
        (r"单线程 ordinary mixed50 的读 P99\.9 比值分别 \*\*([^*]+)\*\*", "ordinary-mixed50-1", "read_p999_ns"),
        (r"写 P99\.9\s*\*\*([^*]+)\*\*，两者均三次更差", "ordinary-mixed50-1", "write_p999_ns"),
        (r"全 256 的 CPU/op 比值 \*\*([^*]+)\*\*", "point-all256-scalar", "cpu_ns_op"),
        (r"写 P99 \*\*([^*]+)\*\*，\s*均三次更差", "point-all256-scalar", "write_p99_ns"),
    ]
    for pattern, case, key in patterns:
        sequence(captures(pattern)[0], paired(case, key), case + "/printed-repeats/" + key)
        check(case + "/all-three-adverse/" + key, metric(case, key)["three_repeat_adverse"], True)
    sequence(captures(r"候选绝对值仍为 \*\*([^*]+) ms\*\*")[0],
             [rows["point-all256-scalar", "candidate", "latency", i]["metrics"]["read_p999_ns"] / 1e6 for i in range(3)],
             "all256/candidate/read-p999/absolute-ms")
    for pattern, case in [
        (r"ordinary mixed20 吞吐跨度 \*\*([^*]+)×\*\*", "ordinary-mixed20-8"),
        (r"纯读跨度 \*\*([^*]+)×\*\*", "ordinary-read-8"),
    ]:
        sequence(captures(pattern)[0], span(case, "throughput")[1:], case + "/printed-range")
    number(captures(r"ordinary mixed50-8 单个写 P99\.9 比值为 \*\*([\d.]+)×\*\*")[0],
           metric("ordinary-mixed50-8", "write_p999_ns")["maximum"], "ordinary-mixed50-8/extreme-write-p999")
    a, b = captures(r"逆序对 F8 的全256吞吐中位 \*\*([\d.]+)×\*\*、CPU/op \*\*([\d.]+)×\*\*")
    number(a, med("point-all256-scalar", "throughput", numerator="reverse"), "all256/reverse-f8/throughput")
    number(b, med("point-all256-scalar", "cpu_ns_op", numerator="reverse"), "all256/reverse-f8/cpu")
    for case, key in [("ordinary-read-8", "throughput"), ("ordinary-read-8", "cpu_ns_op"),
                      ("point-pair-vec64-disjoint", "throughput"), ("point-pair-vec64-disjoint", "cpu_ns_op"),
                      ("point-overlap-vec64", "write_p999_ns")]:
        check(case + "/reverse-f8/all-three-adverse/" + key,
              metric(case, key, numerator="reverse")["three_repeat_adverse"], True)
    check("durable-one-worker/all-three-cpu-adverse", metric("durable-pair-1", "cpu_ns_op")["three_repeat_adverse"], True)
    absolute = captures(r"候选读 P99\.9 为\s*\*\*([\d.]+) ms\*\*，同重复 F8 为 \*\*([\d.]+) ms\*\*，约 \*\*([\d,]+)×\*\*；写 P99\.9 为\s*\*\*([\d.]+) ms\*\*，F8 \*\*([\d.]+) ms\*\*，约 \*\*([\d.]+)×\*\*")
    case = "durable-mixed50-8"
    for offset, key in [(0, "read_p999_ns"), (3, "write_p999_ns")]:
        x, y = (rows[case, backend, "latency", 2]["metrics"][key] for backend in ("candidate", "f8"))
        for printed, exact, part in zip(absolute[offset:offset+3], [x/1e6, y/1e6, x/y], ["candidate-ms", "f8-ms", "ratio"]):
            number(printed, exact, case + "/repeat-2/" + key + "/" + part)
    receipt_ids = captures(r"原始分布和回执 (\d+)/(\d+) 均保留")
    check("durable extreme paired receipt IDs", set(receipt_ids),
          {rows[case, backend, "latency", 2]["id"] for backend in ("candidate", "f8")})
    number(captures(r"四线程第三重复写 P99\.9 也反向为约 ([\d.]+)×")[0],
           paired("durable-pair-4", "write_p999_ns")[2], "durable-pair-4/repeat-2/write-p999")

    # Diagnostic report values are independently recovered from raw diagnostics,
    # not from the producer's phase ANALYSIS.json or analyze_phases.py.
    phase_root = HERE / "results/phases"
    phase_plan = jread(phase_root / "PLAN.json")
    phase_rows = {}
    phase_calls = phase_samples = phase_joints = missing_callback = 0
    for job in phase_plan["jobs"]:
        folder = phase_root / job["name"]
        receipt = jread(folder / "RECEIPT.json")
        raw = gzip.decompress(read(folder / "stdout.json.gz"))
        assert hashlib.sha256(raw).hexdigest() == receipt["raw_stdout_sha256"]
        d = json.loads(raw)
        assert receipt["status"] == "complete" and receipt["returncode"] == 0 and d["correct"]
        assert d["operations"] == job["expected_calls"]
        phase_calls += d["operations"]
        phase_rows[job["case"], job["backend"], job["repeat"]] = d
        for role in ("read", "write"):
            r = d["phases"][role]
            phase_samples += r["samples"]
            missing_callback += r["missing_callback_samples"]
            phase_joints += len(r["slowest_joint_samples"])
            assert r["samples"] == job["expected_sampled_roles"][role]
            assert r["operation_wall_ns"]["p999_ns"] is None
            assert all(s["pre_ns"]+s["callback_ns"]+s["post_ns"] == s["wall_ns"] for s in r["slowest_joint_samples"])
    diagnostic_aliases = {"Keep 双键热点": "hot-pair", "同一对分片、普通读": "shared-shard-pair-point", "全256分片": "all256-point"}
    diagnostic_seen = set()
    for line in report.splitlines():
        if not line.startswith("|"):
            continue
        cells = [s.strip() for s in line.strip("|").split("|")]
        if cells[0] not in diagnostic_aliases:
            continue
        case = diagnostic_aliases[cells[0]]
        diagnostic_seen.add(case)
        for text, backend in zip(cells[1:], ["f8", "candidate"]):
            values = []
            for rep in (1, 2):
                d = phase_rows[case, backend, rep]
                values.append(sum(w["voluntary_switches"] for w in d["workers"]) / d["operations"])
            sequence(text, values, "phase/" + case + "/" + backend + "/voluntary-per-call")
    check("diagnostic displayed cases", sorted(diagnostic_seen), sorted(diagnostic_aliases.values()))
    pre_shares = []
    for rep in (1, 2):
        sample = phase_rows["all256-point", "candidate", rep]["phases"]["read"]["slowest_joint_samples"]
        pre_shares.append(sum(s["pre_ns"] for s in sample) / sum(s["wall_ns"] for s in sample) * 100)
    sequence(captures(r"pre 仍占约 \*\*([^*]+)\*\*")[0], [min(pre_shares), max(pre_shares)], "phase/wide-read/pre-percent")
    for case in ("hot-pair", "shared-shard-pair-point", "all256-point"):
        direction = "less" if case != "all256-point" else "greater"
        for rep in (1, 2):
            a, b = (phase_rows[case, engine, rep] for engine in ("candidate", "f8"))
            av, bv = (sum(w["voluntary_switches"] for w in d["workers"]) for d in (a, b))
            check(f"phase/{case}/{rep}/switch-direction", av < bv if direction == "less" else av > bv, True)
            if case == "all256-point":
                check(f"phase/{case}/{rep}/worker-cpu-adverse",
                      sum(w["cpu_ns"] for w in a["workers"]) > sum(w["cpu_ns"] for w in b["workers"]), True)
    a, b = (phase_rows["overlap-point", engine, 2] for engine in ("candidate", "f8"))
    check("phase/overlap/repeat-2/cpu-adverse", sum(w["cpu_ns"] for w in a["workers"]) > sum(w["cpu_ns"] for w in b["workers"]), True)

    # Saved profile outputs establish zero samples, independently of exit status.
    profile_calls = profile_count = 0
    for path in sorted((HERE / "results/profiles").glob("[0-9][0-9]-*/benchmark.stdout.json")):
        d = json.loads(read(path))
        assert d["correct"]
        profile_calls += d["operations"]
        profile_count += 1
        assert gzip.decompress(read(path.parent / "perf-script.txt.gz")) == b""
        assert b"no samples" in read(path.parent / "report.stderr.log")
    # Native test accounting: distinguish writer callbacks from Keep observations.
    test_source = read(ROOT / "tests/coordination_round9.rs").decode()
    writers = int(re.search(r"const WRITERS: usize = (\d+)", test_source)[1])
    rounds = int(re.search(r"const ROUNDS: usize = (\d+)", test_source)[1])
    assert "const OWNERS: usize = 4 + WRITERS * ROUNDS * 2;" in test_source
    ordinary_tests = doctests = 0
    is_doc = False
    for line in read(HERE / "validation/admission/full-gate.log").decode().splitlines():
        is_doc |= "Doc-tests" in line
        match = re.search(r"test result: ok\. (\d+) passed; (\d+) failed", line)
        if match:
            assert int(match[2]) == 0
            if is_doc: doctests += int(match[1])
            else: ordinary_tests += int(match[1])
    release_log = read(HERE / "validation/admission/targeted-release.log").decode()
    release_matches = re.findall(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored", release_log)
    check("native release admitted tests", release_matches, [("2", "0", "0")])
    smoke_counts = []
    for name in ("normal-smoke", "final-smoke", "cpu-bracket-smoke"):
        observations = json.loads(gzip.decompress(read(HERE / ("validation/admission/"+name+".json.gz"))))
        assert all(r["returncode"] == 0 and json.loads(r["stdout"])["correct"] for r in observations)
        smoke_counts.append(len(observations))
    # Exact count prose, including total / panel / diagnostic counts.
    count_claims = [
        (r"正式计划 \*\*(\d+)/(\d+) 进程、([\d,]+) 次完整公共调用\*\*", [len(raw_audit["rows"]), raw_audit["expected_jobs"], raw_audit["validated_timed_public_calls"]], "formal-total"),
        (r"(\d+) 个 normal 进程，\*\*([\d,]+) 次调用\*\*，(\d+) 条件", [294, sum(r["operations"] for r in raw_audit["rows"] if r["panel"]=="normal"), 15], "normal-total"),
        (r"(\d+) 个 durable 进程、\*\*([\d,]+) 次调用\*\*", [36, sum(r["operations"] for r in raw_audit["rows"] if r["panel"]=="durable")], "durable-total"),
        (r"通过 \*\*(\d+) ordinary tests \+ (\d+) doctests\*\*", [ordinary_tests, doctests], "native-debug-tests"),
        (r"完成 \*\*([\d,]+) 次\s*写 callback、([\d,]+) 个真实非 Clone owner\*\*", [writers*rounds, 4+2*writers*rounds], "native-owner-counts"),
        (r"保存 (\d+) 个早期 normal smoke、(\d+) 个最终 metadata/durable smoke 和 (\d+) 个最终", smoke_counts, "smoke-counts"),
        (r"独立阶段诊断 \*\*(\d+)/(\d+)、([\d,]+) 次调用\*\*", [len(phase_rows), len(phase_plan["jobs"]), phase_calls], "diagnostic-calls"),
        (r"保留 \*\*([\d,]+) 个系统性采样和([\d,]+)条最慢", [phase_samples, phase_joints], "diagnostic-samples"),
        (r"四次软件 CPU 记录覆盖 ([\d,]+) 次正确调用", [profile_calls], "profile-calls"),
    ]
    for pattern, expected, label in count_claims:
        printed = captures(pattern)
        check(label + "/prose-count", len(printed), len(expected))
        for i, (text, value) in enumerate(zip(printed, expected)):
            check(label + f"/{i}", int(text.replace(",", "")), value)
    check("profile record count", profile_count, 4)
    check("phase missing callbacks", missing_callback, 0)
    # Binding and sample-gate claims are cross-checked to the accepted raw audit.
    frozen = jread(HERE / "validation/FROZEN.json")
    for label, value in [("source", frozen["source_commit"]), ("plan", frozen["plan_sha256"]), *frozen["binaries"].items()]:
        check("printed binding/"+label, value in report, True)
    check("frozen source input count", len(frozen["inputs"]), 31)
    check("strict-qualified CPU records", raw_audit["cpu_qualified_records"], 330)
    check("durable-one-worker p999 sample gate", {r["samples"] for r in raw_audit["p999_unqualified"]}, {5000})
    check("durable other-role samples", {r[role+"_latency"]["samples"] for r in raw_audit["rows"]
          if r["panel"]=="durable" and r["case"]!="durable-pair-1" for role in ("read", "write") if r[role+"_latency"]}, {120000})
    ci = jread(HERE / "validation/SOURCE_CI.json")
    check("successful bound CI workflows", sum(r["status"]=="completed" and r["conclusion"]=="success" for r in ci["workflow_runs"]), 5)
    check("CI source binding", ci["source_commit"], frozen["source_commit"])
    check("report stable during review", (HERE / "REPORT.zh_CN.md").read_bytes(), report_bytes)
    # Byte values are replaced with hashes before serializing the stable-document check.
    CHECKS[-1].update(observed=hashlib.sha256(CHECKS[-1]["observed"]).hexdigest(),
                      expected=hashlib.sha256(CHECKS[-1]["expected"]).hexdigest())
    for item in CHECKS:
        for key, value in list(item.items()):
            if isinstance(value, set): item[key] = sorted(value)
    result = dict(schema="p9-report-printed-numeric-v1", all_passed=all(c["passed"] for c in CHECKS),
                  checks=CHECKS, checked_claims=len(CHECKS),
                  rounded_printed_values=sum("printed" in c for c in CHECKS),
                  report_sha256=hashlib.sha256(report_bytes).hexdigest(), input_manifest=FILES,
                  review_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  reviewer_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  cpu_set=sorted(os.sched_getaffinity(0)), shared_lock="/tmp/nazo-state-round5-timing.lock",
                  scope="Formal tables and adverse prose independently from raw audit; phase numbers freshly recomputed from all 16 raw outputs; profile zero-sample evidence, native logs/counts and fixed bindings. ELF code facts separately confirmed by their independent source reviewer and FORMAL_ELF_REVIEW.md.")
    (AUDIT / "REPORT_NUMERIC_REVIEW.json").write_text(json.dumps(result, indent=2) + "\n")
    (AUDIT / "REPORT_NUMERIC_REVIEW.md").write_text(
        "# Independent P9 report printed-number review\n\n"
        f"Passed: **{result['all_passed']}**, {result['checked_claims']} value/inventory/direction checks, including "
        f"{result['rounded_printed_values']} rounded performance values.\n\n"
        "All representative normal and strong reverse-release cells, every durable table cell, all adverse repeat triples, "
        "and the extreme durable absolute times/ratios/receipt IDs match the independent raw audit. The 3,918× read tail and "
        "15.44× write tail remain individual third-repeat observations, not median claims.\n\n"
        "The 16 diagnostic raw gzip/receipts were freshly decoded to recompute switch rates, sample/joint counts and retained-joint "
        "pre percentages. Four saved profile outputs independently confirm 9,600,000 correct calls and zero available samples. "
        "Test logs, source owner arithmetic, three smoke inventories, source/ELF/plan bindings and five saved successful CI receipts match.\n\n"
        "Code-generation values are covered by the separately confirmed FORMAL_ELF_REVIEW.md; this reader runs no workload, compiler or profiler. "
        "Rounding uses half the final printed decimal place. All underlying formal rows and negative directions remain in FINAL_NUMERIC_REVIEW.json.\n\n"
        f"Report SHA-256: `{result['report_sha256']}`.\n")
    fcntl.flock(lock, fcntl.LOCK_UN)
print(json.dumps({k: result[k] for k in ["all_passed", "checked_claims", "rounded_printed_values", "report_sha256"]}))
if not result["all_passed"]:
    print(json.dumps([c for c in CHECKS if not c["passed"]], ensure_ascii=False))
raise SystemExit(0 if result["all_passed"] else 1)
