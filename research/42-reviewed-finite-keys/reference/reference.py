"""One descriptive successful memory tx2 contract against official engines, Linux."""
import argparse
import csv
import fcntl
import hashlib
import json
import math
import os
import platform
import subprocess
from pathlib import Path


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def capture(cmd):
    return subprocess.check_output(cmd, text=True).strip()


def project(raw, engine, phase):
    run = json.loads(raw.read_bytes())
    config, result = run["config"], run["result"]
    assert config["engine"] == engine and config["pass"] == phase
    assert config["keys"] == 65536 and config["threads"] == 4 and config["shards"] == 256
    assert config["seed"] == 42 and config["workload"] == "tx2" and config["mode"] == "memory"
    measure, oracle = result["measurement"], result["oracle"]
    ops = measure["operations"]
    assert measure["transactions"] == ops > 0 and measure["errors"] == 0
    assert len(measure["workers"]) == 4 and sum(w["operations"] for w in measure["workers"]) == ops
    assert oracle["passed"] and oracle["verified_keys"] == 65536 and oracle["kind"] == "exact_per_key_net_delta"
    client_cpu = measure["process_cpu_after_ns"] - measure["process_cpu_before_ns"]
    server_cpu = measure["server_cpu_ns"]
    remote = engine in ("redis", "valkey")
    assert client_cpu == measure["client_cpu_ns"] > 0 and ((server_cpu is not None) == remote)
    assert not remote or server_cpu > 0
    total_cpu = (client_cpu + (server_cpu or 0)) / ops
    assert math.isclose(total_cpu, measure["total_cpu_ns_per_operation"])
    row = dict(engine=engine, phase=phase, operations=ops, seconds=measure["elapsed_seconds"],
               ops_s=measure["operations_per_second"], client_cpu_ns=client_cpu, server_cpu_ns=server_cpu,
               total_cpu_ns_tx=total_cpu, verified_keys=oracle["verified_keys"], errors=measure["errors"])
    for site in ("client", "server", "total"):
        for metric in ("rss_kib", "pss_kib"):
            v = measure[f"{site}_sampled_peak"][metric]
            if site != "server" or remote:
                assert v and v > 0
            row[f"{site}_sampled_peak_{metric}"] = v
    hist = measure["latency"]
    row.update(samples=hist["samples"], p95_ns=None, p99_ns=None, p999_ns=None)
    if phase == "latency":
        bins = measure["latency_hdr"]["recorded_buckets"]
        assert sum(n for _, n in bins) == hist["samples"] == ops and ops >= 100000
        for label, fraction in (("p95_ns", .95), ("p99_ns", .99), ("p999_ns", .999)):
            count = 0
            for upper, n in bins:
                count += n
                if count >= math.ceil(fraction * ops):
                    assert upper == hist[label]
                    row[label] = upper
                    break
    else:
        assert row["samples"] == 0
    row["raw_sha256"] = digest(raw)
    return row, result["effective_configuration"]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for flag in ("closed", "redis", "valkey", "versions", "redis-source", "valkey-tar", "kevy-crate", "raw", "out"):
        p.add_argument("--" + flag, type=Path, required=True)
    p.add_argument("--cpus", default="0,1,2,3")
    p.add_argument("--expected-closed-sha", help="verify an exact reviewed executable when supplied")
    p.add_argument("--lock", type=Path, default=Path("/tmp/nazo-state-round5-timing.lock"))
    a = p.parse_args()
    a.raw.mkdir(parents=True, exist_ok=False)
    a.out.mkdir(parents=True, exist_ok=True)
    refs = json.loads(a.versions.read_text())
    redis_head = capture(["git", "-C", a.redis_source, "rev-parse", "HEAD"])
    assert redis_head == refs["redis"]["commit"]
    assert digest(a.valkey_tar) == refs["valkey"]["archive_sha256"]
    assert digest(a.kevy_crate) == refs["kevy"]["crate_sha256"]
    meta = dict(contract="prevalidated atomic two-key +1/-1 successful memory operations; server via loopback TCP; pipeline=1",
                pairing="one descriptive row per engine/pass, throughput order forward, full-timing order reversed",
                sha256={k: digest(getattr(a, k)) for k in ("closed", "redis", "valkey", "versions")},
                source_pins={k: refs[k] for k in ("redis", "valkey", "kevy")},
                source_checks=dict(redis_git=redis_head, valkey_archive=digest(a.valkey_tar), kevy_crate=digest(a.kevy_crate)),
                kernel=platform.release(), architecture=platform.machine(), available_cpus=sorted(os.sched_getaffinity(0)),
                cpu_affinity=a.cpus, proc_clock_ticks_s=os.sysconf("SC_CLK_TCK"), configs={}, failures=[])
    if a.expected_closed_sha:
        assert digest(a.closed) == a.expected_closed_sha, "closed ELF digest mismatch"
    rows = []
    engines = ("nazo", "kevy", "redis", "valkey")
    print("waiting for exclusive timing lock", flush=True)
    with a.lock.open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        print("timing lock acquired", flush=True)
        for e in ("redis", "valkey"):
            meta[e + "_version"] = capture([getattr(a, e), "--version"])
            assert refs[e]["version"] in meta[e + "_version"]
        for phase, order, seconds in (("throughput", engines, "2"), ("latency", engines[::-1], "5")):
            for e in order:
                tag = f"{phase}-{e}"
                cmd = ["taskset", "-c", a.cpus, a.closed.resolve(), "--engine", e, "--workload", "tx2",
                       "--mode", "memory", "--pass", phase, "--threads", "4", "--shards", "256", "--keys", "65536",
                       "--seed", "42", "--payload", "64", "--seconds", seconds, "--warmup", "0.25", "--pipeline", "1",
                       "--io-threads", "1", "--directory", (a.raw / tag).resolve()]
                if e in ("redis", "valkey"):
                    cmd.extend(["--server", getattr(a, e).resolve()])
                raw = a.raw / (tag + ".json")
                err = a.raw / (tag + ".err")
                with raw.open("wb") as stdout, err.open("wb") as stderr:
                    code = subprocess.run(cmd, stdout=stdout, stderr=stderr).returncode
                try:
                    if code:
                        raise ValueError(f"exit={code}: {err.read_text()[-500:]}")
                    row, effective = project(raw, e, phase)
                    rows.append(row)
                    meta["configs"][e] = effective
                    print(tag, row["operations"], row["samples"], flush=True)
                except (AssertionError, KeyError, ValueError) as exc:
                    meta["failures"].append(dict(phase=phase, engine=e, error=repr(exc), raw_sha256=digest(raw)))
                    print(tag, "failed validation", repr(exc), flush=True)
    with (a.out / "rows.csv").open("w", newline="") as f:
        if rows:
            out = csv.DictWriter(f, fieldnames=list(rows[0]))
            out.writeheader()
            out.writerows(rows)
    (a.out / "metadata.json").write_text(json.dumps(meta, indent=2, ensure_ascii=False) + "\n")
    if len(rows) != 8:
        raise SystemExit("some rows did not qualify; see metadata.json")


if __name__ == "__main__":
    main()
