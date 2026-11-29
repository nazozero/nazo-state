#!/usr/bin/env python3
"""Small source-bound experiment runner. Never invent unavailable PMU data."""
import argparse
import csv
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
BINARY = ROOT / "harness/target/release/bench"

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def execute(argv, **kwargs):
    return subprocess.run([str(x) for x in argv], text=True, capture_output=True,
                          timeout=kwargs.pop("timeout", 120), **kwargs)

def optional_file(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return None

def tool(name):
    found = shutil.which(name)
    local = Path.home() / ".cargo/bin" / name
    if found:
        return found
    if local.is_file():
        return str(local)
    raise RuntimeError(f"{name} is unavailable")

def environment(cpus):
    cpuinfo = optional_file("/proc/cpuinfo") or ""
    first = cpuinfo.split("\n\n")[0]
    fields = dict(line.split(":", 1) for line in first.splitlines() if ":" in line)
    fields = {k.strip(): v.strip() for k, v in fields.items()}
    observed = sorted(os.sched_getaffinity(0))
    topology = {}
    for cpu in cpus:
        base = Path(f"/sys/devices/system/cpu/cpu{cpu}")
        topology[str(cpu)] = {name: optional_file(base / name) for name in [
            "topology/physical_package_id", "topology/core_id", "topology/thread_siblings_list",
            "cpufreq/scaling_governor", "cpufreq/scaling_min_freq", "cpufreq/scaling_max_freq"]}
        topology[str(cpu)]["caches"] = [
            {name: optional_file(index / name) for name in ["level", "type", "size", "coherency_line_size", "shared_cpu_list"]}
            for index in sorted((base / "cache").glob("index*"))]
    cmd = [BINARY, "--case", "cal-noop", "--ops", "10000", "--warmup-ops", "0"]
    probe = execute(cmd)
    if probe.returncode:
        raise RuntimeError(probe.stderr)
    pmu = json.loads(probe.stdout)["pmu"]
    blockers = []
    if not cpus or not set(cpus) <= set(observed):
        blockers.append("requested CPUs are not contained in current affinity")
    if not all(v["topology/core_id"] is not None and v["caches"] for v in topology.values()):
        blockers.append("physical core/cache topology is unavailable")
    if "hypervisor" in fields.get("flags", "").split():
        blockers.append("virtualized CPU exposure; physical backing and tenant exclusivity unverified")
    if pmu["raw_counts"] is None:
        blockers.append("hardware PMU unavailable: " + str(pmu["error"]))
    # An affinity mask and sysfs evidence alone cannot establish that a user has
    # exclusive access to the host. A human/host allocation review is required.
    blockers.append("independently verified exclusive physical-resource reservation is not supplied")
    return {"schema_version": 1, "captured_at_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
            "user_timezone": "Asia/Shanghai", "os": platform.platform(),
            "cpu_advertised": {k: fields.get(k) for k in ["vendor_id", "cpu family", "model", "model name", "stepping", "microcode", "cpu MHz", "cache size", "clflush size"]},
            "hypervisor_flag": "hypervisor" in fields.get("flags", "").split(),
            "allowed_logical_cpus": observed, "requested_logical_cpus": cpus,
            "topology": topology,
            "numa_nodes": [p.name for p in Path("/sys/devices/system/node").glob("node[0-9]*")],
            "isolated_cpus": optional_file("/sys/devices/system/cpu/isolated"),
            "nohz_full": optional_file("/sys/devices/system/cpu/nohz_full"),
            "cpuset_partition": optional_file("/sys/fs/cgroup/cpuset.cpus.partition"),
            "cpu_max": optional_file("/sys/fs/cgroup/cpu.max"),
            "perf_event_paranoid": optional_file("/proc/sys/kernel/perf_event_paranoid"),
            "affinity_note": "logical affinity does not establish physical exclusivity",
            "pmu_probe": pmu, "formal_admission": "blocked", "blockers": blockers}

def source_manifest():
    sources = sorted(p for p in (ROOT / "harness").rglob("*")
                     if p.is_file() and "target" not in p.parts and p.suffix in {".rs", ".toml", ".lock"})
    return {"commit": execute(["git", "rev-parse", "HEAD"], cwd=REPO).stdout.strip(),
            "source_changes": execute(["git", "status", "--porcelain", "--", str(ROOT / "harness")], cwd=REPO).stdout,
            "rustc": execute([tool("rustc"), "+1.100.0", "--version", "--verbose"]).stdout.strip(),
            "binary_sha256": sha(BINARY), "sources": {str(p.relative_to(REPO)): sha(p) for p in sources},
            "rustflags": os.environ.get("RUSTFLAGS", ""),
            "profile": "release, thin LTO, codegen-units=1; standard System allocator with disabled TLS census hooks"}

def scenario(case, n=4096, ops=100_000, threads=1, key=16, payload=64, **kw):
    return dict(case=case, n=n, ops=ops, threads=threads, key=key, payload=payload, **kw)

def scenarios(profile, names):
    if profile == "smoke":
        return [scenario(name, n=32, ops=32, threads=2 if "writer-readers" in name else 1,
                         payload=16 if "inline" in name else 64) for name in names]
    rows = []
    scalar = ["seal-read", "direct-atomic-read", "row-lock-read", "seal-replace", "direct-atomic-replace", "row-lock-replace"]
    for n in [64, 4096, 65535]:
        rows += [scenario(c, n=n, ops=200_000) for c in scalar]
    for n in [1, 256, 4096]:
        rows += [scenario(c, n=n, ops=50_000) for c in ["group-gauge-word", "group-gauge-line", "group-gauge-fused", "group-lock"]]
    for n in [4, 64, 1024, 16384]:
        count = max(64, min(50_000, 2_000_000 // n))
        rows += [scenario(c, n=n, ops=count) for c in names if c.startswith("orbit-") and "inline" not in c]
    for payload in [16, 64, 256]:
        rows += [scenario(c, n=64, ops=10_000, payload=payload) for c in names if "orbit-inline" in c]
    for n in [16, 256, 4096]:
        for key in [8, 128]:
            count = max(128, min(10_000, 1_000_000 // n))
            rows += [scenario(c, n=n, ops=count, key=key) for c in ["marked-finder", "marked-plan", "marked-cycle", "marked-churn"]]
    for threads in [2, 4, 8]:
        rows += [scenario(c, n=4096, ops=100_000, threads=threads) for c in scalar[:3]]
        rows += [scenario(c, n=4096, ops=50_000, threads=threads) for c in names if "one-writer-readers" in c]
    for threads in [1, 2, 4, 8]:
        rows += [scenario(c, ops=200_000, threads=threads) for c in ["cal-atomic-packed", "cal-atomic-padded"]]
    for n in [64, 4096, 131072, 1048576]:
        rows += [scenario(c, n=n, ops=100_000) for c in ["cal-dependent8", "cal-independent8"]]
    for key in [8, 32, 128, 1024]:
        rows += [scenario(c, key=key, ops=50_000) for c in ["cal-key-eq", "cal-key-scalar"]]
    for payload in [8, 64, 1024]:
        rows.append(scenario("cal-allocate", payload=payload, ops=100_000))
    for key in [8, 128]:
        rows += [scenario(c, key=key) for c in names if c.startswith("native-")]
    rows.append(scenario("cal-noop", ops=200_000))
    return rows

def command(item, seed, sample=0, census=False):
    result = [str(BINARY), "--case", item["case"], "--n", str(item["n"]), "--ops", str(item["ops"]),
              "--threads", str(item["threads"]), "--key-bytes", str(item["key"]),
              "--payload-bytes", str(item["payload"]), "--sample-every", str(sample), "--seed", str(seed)]
    if census:
        result.append("--census")
    return result

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=["smoke", "explore"], default="smoke")
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--cpus", default="0,1,2,3,4,5,6,7")
    parser.add_argument("--output", type=Path, default=ROOT / "work/run")
    parser.add_argument("--mode", choices=["exploratory", "formal"], default="exploratory")
    parser.add_argument("--seed", type=int, default=1312905807)
    parser.add_argument("--case", action="append", help="limit to named cases")
    parser.add_argument("--tails", action="store_true", help="separate 100000-operation all-sample latency pass")
    parser.add_argument("--census", action="store_true", help="separate allocator census pass")
    args = parser.parse_args()
    cpus = [int(x) for x in args.cpus.split(",")]
    if len(cpus) != len(set(cpus)):
        raise SystemExit("CPU mask contains duplicates")
    build_command = [tool("cargo"), "+1.100.0", "build", "--release", "--offline", "--manifest-path", ROOT / "harness/Cargo.toml"]
    build = execute(build_command, timeout=120)
    if build.returncode:
        raise SystemExit(build.stderr)
    metadata = source_manifest()
    metadata["build_command"] = [str(x) for x in build_command]
    metadata["run_command"] = [sys.executable] + sys.argv
    if "release: 1.100.0" not in metadata["rustc"]:
        raise SystemExit("exact Rust 1.100.0 is required")
    env = environment(cpus)
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "environment.json").write_text(json.dumps(env, indent=2) + "\n")
    (args.output / "source.json").write_text(json.dumps(metadata, indent=2) + "\n")
    if args.mode == "formal":
        raise SystemExit("Formal measurements blocked: " + "; ".join(env["blockers"]) + ". Use EXPERIMENTS.md for independent host admission; this runner cannot certify physical ownership.")
    if not set(cpus) <= set(env["allowed_logical_cpus"]):
        raise SystemExit("requested CPUs unavailable")
    names = execute([BINARY, "--list"]).stdout.splitlines()
    selected = scenarios(args.profile, names)
    if args.case:
        if set(args.case) - set(names):
            raise SystemExit("unknown case filter")
        selected = [s for s in selected if s["case"] in args.case]
    selected = [s for s in selected if s["threads"] <= len(cpus)]
    (args.output / "matrix.json").write_text(json.dumps({"seed": args.seed, "repetitions": args.repetitions, "scenarios": selected}, indent=2) + "\n")
    columns = ["sequence", "repetition", "evidence_class", "case", "pass", "n", "threads", "key_bytes", "payload_bytes", "seed", "operations", "elapsed_ns", "ns_per_op", "ops_per_second", "samples", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "checksum", "peak_rss_kib", "software_work", "pmu"]
    rows = []
    semantics = {}
    def one(item, repetition, sample=0, census=False):
        run_env = dict(os.environ, NAZO_CPUS=",".join(map(str, cpus[:item["threads"]])))
        argv = ["taskset", "-c", run_env["NAZO_CPUS"]] + command(item, args.seed + repetition, sample, census)
        proc = execute(argv, env=run_env, timeout=120)
        if proc.returncode:
            (args.output / "failure.json").write_text(json.dumps({"argv": argv, "returncode": proc.returncode, "stderr": proc.stderr}, indent=2))
            raise RuntimeError(proc.stderr)
        r = json.loads(proc.stdout)
        semantics[r["case"]] = r["semantics"]
        row = {k: r.get(k) for k in columns}
        row.update(sequence=len(rows), repetition=repetition, evidence_class="exploratory_unisolated", n=item["n"], threads=item["threads"], key_bytes=item["key"], payload_bytes=item["payload"], seed=args.seed+repetition)
        row.update({k: r["latency"][k] for k in ["samples", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns"]})
        row["software_work"] = json.dumps(r["software_work"], sort_keys=True, separators=(",", ":"))
        row["pmu"] = json.dumps(r["pmu"], sort_keys=True, separators=(",", ":"))
        rows.append(row)
        # A small per-run aggregate receipt is retained; latency samples are not.
        with (args.output / "rows.csv").open("w", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=columns)
            writer.writeheader(); writer.writerows(rows)
        if len(rows) % 10 == 0:
            print(f"completed {len(rows)} rows; last={r['case']} {r['pass']}", flush=True)
    for repetition in range(args.repetitions):
        ordered = selected.copy(); random.Random(args.seed + repetition).shuffle(ordered)
        for item in ordered:
            one(item, repetition)
    # Tails and allocation instrumentation have different observation costs.
    priority = [s for s in selected if s["n"] in [64, 4096] and s["threads"] in [1, 4] and s["key"] in [16, 128]]
    if args.tails:
        for item in priority:
            if item["case"].startswith("orbit-") and item["n"] > 64:
                continue  # a separately declared sweep can measure this expensive tail
            one(dict(item, ops=100_000), 0, sample=1)
    if args.census:
        done = set()
        for item in selected:
            key = (item["case"], item["threads"])
            if key not in done:
                one(dict(item, n=min(item["n"], 64), ops=1024), 0, census=True)
                done.add(key)
    (args.output / "semantics.json").write_text(json.dumps(semantics, indent=2) + "\n")
    final_source = source_manifest()
    unchanged = all(metadata[k] == final_source[k] for k in ["sources", "binary_sha256", "rustc", "rustflags"])
    (args.output / "integrity.json").write_text(json.dumps({"source_and_binary_unchanged_during_matrix": unchanged}, indent=2) + "\n")
    if not unchanged:
        raise SystemExit("Source or binary changed during matrix: rows are not an accepted fixed-source experiment")
    print(json.dumps({"rows":len(rows), "output":str(args.output), "formal_admission":"blocked", "evidence_class":"exploratory_unisolated"}), flush=True)

if __name__ == "__main__":
    main()
