"""Verify fresh GitHub Actions receipts and retain their original artifact ZIPs."""
import argparse
import csv
import io
import json
import statistics
import subprocess
import time
from pathlib import Path
from zipfile import ZipFile

from archive_hosted import REPO, api, digest, register

def checked_run(run, sha):
    for _ in range(100):
        info = api(f"actions/runs/{run}")
        assert info["head_sha"] == sha
        if info["status"] == "completed":
            return info
        time.sleep(20)
    raise TimeoutError(run)

def command_summary(raw):
    rows = [json.loads(line) for line in raw.splitlines()]
    engines = {"main", "candidate", "redis", "valkey"}
    assert len(rows) == 6 * 11 * len(engines)
    assert {r["engine"] for r in rows} == engines
    assert all(r.get("ops", 0) > 0 and not r.get("error") for r in rows)
    out = io.StringIO()
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(["profile", "command", "arm", "rounds", "samples_per_round", "ops_s", "cpu_us_op",
                     "pss_kib", "p99_us", "p999_us", "paired_ops_vs_main"])
    med = statistics.median
    for profile, command in sorted({(r["profile"], r["command"]) for r in rows}):
        by_arm = {arm: sorted([r for r in rows if (r["profile"], r["command"], r["engine"]) ==
                               (profile, command, arm)], key=lambda r: r["round"]) for arm in engines}
        def qps(r):
            return r["ops"] * 1e9 / r["wall_ns"]
        for arm in sorted(engines):
            rs = by_arm[arm]
            assert [r["round"] for r in rs] == list(range(1, 7))
            assert [r["seed"] for r in rs] == [r["seed"] for r in by_arm["main"]]
            count = min(r["samples"] for r in rs)
            tail = lambda k, minimum: round(med(r[k]/1000 for r in rs), 3) if count >= minimum else ""
            writer.writerow([profile, command, arm, len(rs), count, round(med(map(qps, rs)), 2),
                             round(med(r["server_cpu_ns"]/r["ops"]/1000 for r in rs), 4),
                             med(r["server_pss_kib"] for r in rs), tail("sample_p99_ns", 1000),
                             tail("sample_p999_ns", 100000),
                             round(med(qps(r)/qps(a) for r,a in zip(rs,by_arm["main"])), 5)])
    return out.getvalue()

def capture(root, label, run, sha):
    info = checked_run(run, sha)
    folder = root / label
    folder.mkdir(parents=True)
    jobs = api(f"actions/runs/{run}/jobs?per_page=100")
    assert len(jobs["jobs"]) == jobs["total_count"]
    (folder/"jobs.json").write_text(json.dumps(jobs["jobs"], indent=1) + "\n")
    arts = api(f"actions/runs/{run}/artifacts?per_page=100")
    assert len(arts["artifacts"]) == arts["total_count"]
    index = {"run":run, "workflow_sha":sha, "conclusion":info["conclusion"], "artifacts":{}}
    for a in arts["artifacts"]:
        assert a["workflow_run"]["head_sha"] == sha and a["workflow_run"]["id"] == run
        name = a["name"]
        assert name and all(c.isalnum() or c in "-_" for c in name)
        output = folder / (name + ".zip")
        with output.open("wb") as dest:
            subprocess.run(["gh", "api", f"repos/{REPO}/actions/artifacts/{a['id']}/zip"], stdout=dest, check=True)
        raw = output.read_bytes()
        assert len(raw) == a["size_in_bytes"] and "sha256:"+digest(raw) == a["digest"]
        with ZipFile(output) as archive:
            members={m.filename:digest(archive.read(m)) for m in archive.infolist() if not m.is_dir()}
            assert len(members) == sum(not m.is_dir() for m in archive.infolist())
            index["artifacts"][name]={"id":a["id"],"zip_bytes":len(raw),"sha256":digest(raw),"members":members}
            if name in {"large-peer", "large-peer-final"} and "windows.jsonl" in members:
                result=command_summary(archive.read("windows.jsonl"))
                (folder/"large-commands.csv").write_text(result)
                print("COMMANDS", label, result, sep="\n", flush=True)
            for file in ["numeric-summary.csv","A-stack.csv","B-stack.csv","rx.csv","summary.csv","paired.csv"]:
                if name in {"continuation-embedded","continuation-rx","handoff"} and file in members:
                    print("MEASURED", name, file, archive.read(file).decode(), sep="\n", flush=True)
            if name.startswith("composite-") and "revision.txt" in members:
                assert archive.read("revision.txt").decode().splitlines()[0]==sha
    (folder/"index.json").write_text(json.dumps(index,sort_keys=True,indent=1)+"\n")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output",type=Path)
    parser.add_argument("run",nargs="+",help="label:run_id:workflow_commit")
    parser.add_argument("--register",action="store_true")
    args=parser.parse_args()
    for spec in args.run:
        label,num,sha=spec.split(":")
        capture(args.output,label,int(num),sha)
    if args.register:
        register(args.output)
