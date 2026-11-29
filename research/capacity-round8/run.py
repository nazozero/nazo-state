#!/usr/bin/env python3
"""Run the frozen finite Q8 plan; retain every raw stream and validate summaries.

  python3 run.py plan
  python3 run.py run --output /tmp/q8-new-campaign --build-receipt /tmp/q8-build.json
  python3 run.py summarize /tmp/q8-new-campaign

No compilation is performed. The runner never resumes or overwrites a campaign.
"""
import argparse
from collections import defaultdict
import datetime
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import statistics
import subprocess
import time
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
COMPILE_INPUTS = ["src/store.rs", "research/capacity-round8/f7_store.rs",
    "research/capacity-round8/bench/src/main.rs", "research/capacity-round8/bench/src/metrics.rs",
    "research/capacity-round8/bench/Cargo.toml", "research/capacity-round8/bench/Cargo.lock",
    "research/capacity-round8/bench/rust-toolchain.toml"]


def sha_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    return sha_bytes(Path(path).read_bytes())


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT).decode().strip()


def write_json(path, value):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, separators=(",", ":"), ensure_ascii=False) + "\n")
    temporary.replace(path)


def jobs_for(plan):
    conditions = plan["conditions"]
    assert len(conditions) == plan["expected_conditions"]
    assert len({c["id"] for c in conditions}) == len(conditions)
    assert sum(len(c["variants"]) for c in conditions) == plan["expected_configurations"]
    jobs = []
    for mi, (mode, repeats) in enumerate(plan["repetitions"].items()):
        for repeat in range(repeats):
            offset = (repeat + mi) % len(conditions)
            order = list(range(len(conditions)))
            order = order[offset:] + order[:offset]
            for ci in order:
                c = conditions[ci]
                variants = c["variants"]
                offset_v = (repeat + ci) % len(variants)
                variants = variants[offset_v:] + variants[:offset_v]
                if (repeat + mi) % 2:
                    variants = list(reversed(variants))
                for v in variants:
                    job = {k: value for k, value in c.items() if k not in ("variants", "id")}
                    job.update(v)
                    job.update(condition=c["id"], mode=mode, repeat=repeat,
                        seed=plan["seed_base"] + repeat * plan["seed_stride"])
                    job["id"] = f"{len(jobs)+1:04d}-{mode}-r{repeat+1}-{c['id']}-{v['engine']}-{v['policy']}"
                    jobs.append(job)
    assert len(jobs) == plan["expected_processes"]
    return jobs


def source_snapshot(paths):
    return {p: sha(ROOT / p) for p in paths}


def dependency_snapshot(receipt):
    cargo_home = receipt["environment"].get("CARGO_HOME") or os.environ.get("CARGO_HOME")
    if not cargo_home:
        raise ValueError("build receipt must identify CARGO_HOME for dependency-source verification")
    sources = Path(cargo_home) / "registry/src"
    observed = {}
    for name_version, expected in receipt["dependencies"].items():
        name, version = name_version.rsplit("@", 1)
        candidates = list(sources.glob(f"*/{name}-{version}"))
        if len(candidates) != 1:
            raise ValueError(f"ambiguous or missing locked dependency source: {name_version}")
        directory = candidates[0]
        files = sorted(p for p in directory.rglob("*")
            if p.is_file() and "target" not in p.relative_to(directory).parts)
        listing = "".join(f"{p.relative_to(directory)}\0{sha(p)}\n" for p in files)
        observed[name_version] = {"source": expected["source"], "files": len(files),
            "directory_content_sha256": sha_bytes(listing.encode())}
    return observed


def freeze(receipt_path, plan_path):
    receipt = json.loads(receipt_path.read_text())
    assert receipt["schema"] == 1
    assert set(receipt["source_before"]) == set(COMPILE_INPUTS), "unexpected build input set"
    assert receipt["source_before"] == receipt["source_after"] == source_snapshot(COMPILE_INPUTS)
    assert receipt["compiler"].startswith("rustc 1.100.0 "), "exact requested compiler required"
    for kind, features in [("normal", []), ("census", ["census"])]:
        b = receipt["binaries"][kind]
        assert b["features"] == features and b["profile"] == "release"
        assert sha(b["path"]) == b["sha256"], f"{kind} ELF differs from build receipt"
    assert dependency_snapshot(receipt) == receipt["dependencies"], "dependency sources changed after build"
    paths = sorted(set(COMPILE_INPUTS + [str(Path(__file__).resolve().relative_to(ROOT)),
        str(plan_path.relative_to(ROOT)), "research/capacity-round8/build.py"]))
    inputs = source_snapshot(paths)
    # Source must be committed. Later report-only edits do not relabel this identity.
    for p, h in inputs.items():
        committed = subprocess.check_output(["git", "show", f"HEAD:{p}"], cwd=ROOT)
        assert sha_bytes(committed) == h, f"input is not frozen in HEAD: {p}"
    lock = tomllib.loads((HERE / "bench/Cargo.lock").read_text())
    return {"git_head": git("rev-parse", "HEAD"), "git_tree": git("rev-parse", "HEAD^{tree}"),
        "inputs": inputs, "build_receipt_sha256": sha(receipt_path), "build_receipt": receipt,
        "dependency_lock": [{k: p[k] for k in ("name", "version", "source", "checksum") if k in p}
            for p in lock["package"]]}


def check_identity(frozen, receipt_path):
    assert git("rev-parse", "HEAD") == frozen["git_head"], "HEAD moved during campaign"
    assert source_snapshot(frozen["inputs"]) == frozen["inputs"], "measurement input changed"
    assert sha(receipt_path) == frozen["build_receipt_sha256"], "build receipt changed"
    for kind, b in frozen["build_receipt"]["binaries"].items():
        assert sha(b["path"]) == b["sha256"], f"{kind} ELF changed"


def host_snapshot():
    def read(path):
        try:
            return Path(path).read_text()
        except OSError as error:
            return {"unavailable": str(error)}
    return {"utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "uname": list(platform.uname()), "affinity": sorted(os.sched_getaffinity(0)),
        "cpuinfo": read("/proc/cpuinfo"), "loadavg": read("/proc/loadavg"),
        "cpu_max": read("/sys/fs/cgroup/cpu.max"),
        "cpuset": read("/sys/fs/cgroup/cpuset.cpus.effective"),
        "pmu_collected": False, "physical_exclusivity_established": False,
        "lock_scope": "cooperating local jobs only; not proof of exclusive hardware"}


def validate_stream(data, job, plan):
    rows = [json.loads(line) for line in data.decode().splitlines() if line.strip()]
    starts = [r for r in rows if r.get("kind") == "start"]
    totals = [r for r in rows if r.get("kind") == "total"]
    phases = [r for r in rows if r.get("kind") == "phase"]
    assert len(starts) == len(totals) == 1 and len(rows) == len(phases) + 2
    start, total = starts[0], totals[0]
    for field in ("scenario", "engine", "layout", "policy", "n", "shards", "ops", "seed", "mode"):
        assert start[field] == job[field], f"start mismatch: {field}"
    assert start["expiry_denom"] == job["denom"]
    assert start["census_build"] == (job["mode"] == "census")
    assert [p["phase"] for p in phases] == plan["phases"][job["scenario"]]
    included = [p for p in phases if p["phase"] not in plan["excluded_total_phases"]]
    assert total["measured_phases"] == len(included)
    for field in ("wall_ns", "cpu_ns", "logical_ops"):
        assert total[field] == sum(p[field] for p in included), f"total mismatch: {field}"
    assert next(p for p in phases if p["phase"] == "final_delete")["geometry"]["resident"] == 0
    for p in phases:
        assert (p["allocation"] is not None) == (job["mode"] == "census")
        h = p["latency"]
        if job["mode"] != "latency":
            assert h is None
            continue
        assert h["n"] == p["calls"] and h["n"] > 0
        bins = h["bins"]
        assert all(isinstance(v, int) and v >= 0 and isinstance(c, int) and c > 0 for v, c in bins)
        assert all(bins[i][0] < bins[i+1][0] for i in range(len(bins)-1))
        assert sum(c for _, c in bins) == h["n"] and h["max_ns"] == bins[-1][0]
        for field, numer, denom, minimum in [("p50_ns",1,2,2),("p95_ns",95,100,1000),
                ("p99_ns",99,100,10000),("p999_ns",999,1000,100000)]:
            if h["n"] < minimum:
                assert h[field] is None
                continue
            rank, count = (h["n"] * numer + denom - 1) // denom, 0
            for value, freq in bins:
                count += freq
                if count >= rank:
                    assert h[field] == value, f"histogram quantile mismatch: {field}"
                    break
    return rows


def raw_file(out, job_id, name, data):
    path = out / "raw" / f"{job_id}.{name}.gz"
    packed = gzip.compress(data, mtime=0)
    path.write_bytes(packed)
    return {"path": str(path.relative_to(out)), "sha256": sha_bytes(data),
        "gzip_sha256": sha_bytes(packed), "bytes": len(data), "gzip_bytes": len(packed)}


def execute(job, binary, plan, deadline):
    args = ["taskset", "-c", str(plan["cpu"]), binary] + [str(job[k]) for k in
        ("scenario", "engine", "layout", "policy", "n", "shards", "ops", "mode", "seed", "denom")]
    start = time.monotonic()
    process = subprocess.Popen(args, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        start_new_session=True)
    reason = None
    try:
        stdout, stderr = process.communicate(timeout=min(plan["process_timeout_seconds"], deadline-start))
    except (subprocess.TimeoutExpired, KeyboardInterrupt) as error:
        reason = "timeout" if isinstance(error, subprocess.TimeoutExpired) else "interrupted"
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        stdout, stderr = process.communicate()
    return {"argv": args, "exit_code": process.returncode, "elapsed_seconds": time.monotonic()-start,
        "termination": reason}, stdout, stderr


def run(args):
    plan_path = args.plan.resolve()
    plan = json.loads(plan_path.read_text())
    jobs = jobs_for(plan)
    receipt_path = args.build_receipt.resolve()
    frozen = freeze(receipt_path, plan_path)
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    (out / "raw").mkdir()
    write_json(out / "plan.json", plan)
    write_json(out / "schedule.json", jobs)
    manifest = {"schema":1, "status":"running", "source_before":frozen,
        "host_before":host_snapshot(), "planned":len(jobs), "runs":[]}
    write_json(out / "manifest.json", manifest)
    began = time.monotonic()
    queued_seconds = 0.0
    def timing():
        wall = time.monotonic() - began
        return {"wall_seconds":wall, "queued_seconds":queued_seconds,
            "active_seconds":max(0.0, wall-queued_seconds)}
    stop = None
    with open(plan["lock_path"], "a") as lock:
        for index, job in enumerate(jobs):
            if timing()["active_seconds"] >= plan["active_budget_seconds"]:
                stop = stop or "active_campaign_budget_exhausted"
            if stop:
                manifest["runs"].append({"job":job,"status":"not_started","reason":stop})
                continue
            wait_began = time.monotonic()
            next_notice = wait_began + 30
            try:
                while True:
                    try:
                        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        break
                    except BlockingIOError:
                        now = time.monotonic()
                        if now >= next_notice:
                            print(json.dumps({"status":"waiting_for_lock", "lock":plan["lock_path"],
                                "next_job":job["id"], "queued_seconds":queued_seconds+now-wait_began,
                                "wall_seconds":now-began,
                                "active_seconds":wait_began-began-queued_seconds}), flush=True)
                            next_notice = now + 30
                        time.sleep(1.0)
            except KeyboardInterrupt:
                stop = "interrupted_while_waiting_for_lock"
            finally:
                queued_seconds += time.monotonic() - wait_began
            if stop:
                manifest["runs"].append({"job":job,"status":"not_started","reason":stop})
                continue
            deadline = began + plan["active_budget_seconds"] + queued_seconds
            record = {"job":job}
            try:
                check_identity(frozen, receipt_path)
                kind = "census" if job["mode"] == "census" else "normal"
                details, stdout, stderr = execute(job, frozen["build_receipt"]["binaries"][kind]["path"], plan, deadline)
                record.update(details)
                record["stdout"] = raw_file(out, job["id"], "stdout.jsonl", stdout)
                record["stderr"] = raw_file(out, job["id"], "stderr.txt", stderr)
                record["status"] = "failed"
                if details["exit_code"] == 0 and details["termination"] is None:
                    validate_stream(stdout, job, plan)
                    record["status"] = "ok"
                if details["termination"] == "interrupted":
                    stop = "interrupted"
                check_identity(frozen, receipt_path)
            except Exception as error:
                record.update(status="failed", error=f"{type(error).__name__}: {error}")
                if "stdout" not in record:
                    record["stdout"] = raw_file(out, job["id"], "stdout.jsonl", b"")
                    record["stderr"] = raw_file(out, job["id"], "stderr.txt", b"")
                # An identity failure prevents later samples from receiving a false frozen identity.
                try:
                    check_identity(frozen, receipt_path)
                except (AssertionError, ValueError, OSError, subprocess.SubprocessError) as identity_error:
                    stop = f"identity_changed: {identity_error}"
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
            manifest["runs"].append(record)
            manifest.update(timing())
            write_json(out / "manifest.json", manifest)
            if (index+1) % 10 == 0 or index+1 == len(jobs):
                print(json.dumps({"completed_attempts":index+1,"planned":len(jobs),
                    **{k:round(v,2) for k,v in timing().items()},
                    "failed":sum(r["status"]=="failed" for r in manifest["runs"])}), flush=True)
    try:
        check_identity(frozen, receipt_path)
        after_dependencies = dependency_snapshot(frozen["build_receipt"])
        assert after_dependencies == frozen["build_receipt"]["dependencies"]
        manifest["source_after"] = {"git_head":git("rev-parse","HEAD"),
            "git_tree":git("rev-parse","HEAD^{tree}"), "inputs":source_snapshot(frozen["inputs"]),
            "binaries":{k:sha(v["path"]) for k,v in frozen["build_receipt"]["binaries"].items()},
            "dependencies":after_dependencies, "verified_equal":True}
    except (AssertionError, ValueError, OSError, subprocess.SubprocessError) as error:
        stop = stop or f"final_identity_failed: {error}"
        manifest["source_after"] = {"verified_equal":False,"error":str(error)}
    manifest.update(status="complete" if not stop and all(r["status"]=="ok" for r in manifest["runs"]) else "incomplete",
        stop_reason=stop, host_after=host_snapshot(), **timing())
    write_json(out / "manifest.json", manifest)
    summarize(out)
    print(json.dumps({"campaign":str(out),"status":manifest["status"],"runs":len(manifest["runs"])}),flush=True)
    return 0 if manifest["status"] == "complete" else 1


def numeric(row):
    fields = {k:row[k] for k in ("wall_ns","cpu_ns","calls","logical_ops","allocation","memory","geometry","latency") if k in row}
    flat = {}
    def visit(value, path):
        if isinstance(value, dict):
            for k,v in value.items():
                if k != "bins":
                    visit(v, f"{path}.{k}" if path else k)
        elif isinstance(value,(int,float)) and not isinstance(value,bool):
            flat[path] = value
    visit(fields, "")
    for denom in ("calls","logical_ops"):
        if row.get(denom,0):
            for field in ("wall_ns","cpu_ns"):
                flat[f"derived.{field}_per_{denom}"] = row[field]/row[denom]
    if row.get("logical_ops",0) and row["wall_ns"]:
        flat["derived.logical_ops_per_second"] = row["logical_ops"]*1e9/row["wall_ns"]
    return flat


def stats(values):
    return {"n":len(values),"median":statistics.median(values),"min":min(values),"max":max(values)}


def summarize(out):
    manifest = json.loads((out / "manifest.json").read_text())
    plan = json.loads((out / "plan.json").read_text())
    cells, paired_runs = defaultdict(lambda:defaultdict(list)), {}
    observations = []
    for run in manifest["runs"]:
        if "stdout" not in run:
            continue
        for stream in ("stdout","stderr"):
            meta=run[stream]; packed=(out/meta["path"]).read_bytes()
            assert sha_bytes(packed)==meta["gzip_sha256"]
            assert sha_bytes(gzip.decompress(packed))==meta["sha256"]
        if run["status"] != "ok":
            continue
        job = run["job"]
        rows = validate_stream(gzip.decompress((out/run["stdout"]["path"]).read_bytes()), job, plan)
        for row in rows:
            if row["kind"] not in ("phase","total"):
                continue
            phase=row.get("phase","total")
            values=numeric(row)
            key=(job["condition"],job["engine"],job["policy"],job["mode"],phase)
            for metric, value in values.items():
                cells[key][metric].append(value)
            paired_runs[(*key,job["repeat"])]=values
            observations.append({"job":job["id"],"condition":job["condition"],"engine":job["engine"],
                "policy":job["policy"],"mode":job["mode"],"repeat":job["repeat"],"seed":job["seed"],
                "phase":phase,"unit":row.get("unit","mixed lifecycle"),"metrics":values})
    summaries=[{"condition":k[0],"engine":k[1],"policy":k[2],"mode":k[3],"phase":k[4],
        "metrics":{m:stats(v) for m,v in sorted(fields.items())}} for k,fields in sorted(cells.items())]
    pairs=[]
    for c in plan["conditions"]:
        variants=[(v["engine"],v["policy"]) for v in c["variants"]]
        comparisons=[(variants[0],v) for v in variants[1:]]
        if ("q8","shrink") in variants and variants[0] != ("q8","retain"):
            comparisons.append((("q8","retain"),("q8","shrink")))
        for ref,target in comparisons:
            for mode,repeats in plan["repetitions"].items():
                for phase in plan["phases"][c["scenario"]]+["total"]:
                    ratios=defaultdict(list)
                    for repeat in range(repeats):
                        a=paired_runs.get((c["id"],*ref,mode,phase,repeat))
                        b=paired_runs.get((c["id"],*target,mode,phase,repeat))
                        if a is None or b is None:
                            continue
                        for metric in a.keys() & b.keys():
                            if a[metric] != 0:
                                ratios[metric].append(b[metric]/a[metric])
                    if ratios:
                        pairs.append({"condition":c["id"],"reference":list(ref),"candidate":list(target),
                            "mode":mode,"phase":phase,"candidate_over_reference":{
                                m:{**stats(v),"below_one":sum(x<1 for x in v),"equal_one":sum(x==1 for x in v),
                                   "above_one":sum(x>1 for x in v)} for m,v in sorted(ratios.items())}})
    write_json(out / "observations.json",observations)
    write_json(out / "summary.json",{"schema":1,"campaign_status":manifest["status"],
        "planned":manifest["planned"],"ok":sum(r["status"]=="ok" for r in manifest["runs"]),
        "failed":sum(r["status"]=="failed" for r in manifest["runs"]),
        "not_started":sum(r["status"]=="not_started" for r in manifest["runs"]),
        "scope":plan["scope"],"total_contract":plan["total_contract"],"cells":summaries,"paired":pairs})
    return {"observations":len(observations),"summary_cells":len(summaries),"paired_cells":len(pairs)}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest="command",required=True)
    p=sub.add_parser("plan");p.add_argument("--plan",type=Path,default=HERE/"PLAN.json")
    p=sub.add_parser("run");p.add_argument("--plan",type=Path,default=HERE/"PLAN.json")
    p.add_argument("--output",type=Path,required=True);p.add_argument("--build-receipt",type=Path,required=True)
    p=sub.add_parser("summarize");p.add_argument("campaign",type=Path)
    args=parser.parse_args()
    if args.command=="plan":
        plan=json.loads(args.plan.read_text());jobs=jobs_for(plan)
        print(json.dumps({"conditions":len(plan["conditions"]),"configurations":plan["expected_configurations"],
            "processes":len(jobs),"modes":{m:sum(j["mode"]==m for j in jobs) for m in plan["repetitions"]},
            "active_budget_seconds":plan["active_budget_seconds"],"lock":plan["lock_path"]},indent=2))
        return 0
    if args.command=="summarize":
        print(json.dumps(summarize(args.campaign.resolve()),indent=2));return 0
    return run(args)


if __name__=="__main__":
    raise SystemExit(main())
