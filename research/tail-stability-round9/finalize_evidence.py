#!/usr/bin/env python3
"""Archive the finite U9 ledgers and verify the source-bound retained package."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
RESULTS = HERE / "results"
PANELS = ("durability", "memory", "transactions", "trace", "trace-control", "checkpoint")
F8 = "cb6b816923bd6f074599e7eda7afed3dea2df7d5"
SOURCE = "03d81b36cfb2a50a06f1203fb84f7b0faf3116e4"
LOCAL_SOURCE = "b5d51f72e94a8eac814edb564441b734d215f22f"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=REPO)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    allowed = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {8 if 8 in allowed else min(allowed)})
    destination = RESULTS / "artifact-manifest.json"
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        print("waiting for shared lock", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        if args.verify_only:
            manifest = json.loads(destination.read_text())
            for item in manifest["files"]:
                path = REPO / item["path"]
                assert path.stat().st_size == item["bytes"]
                assert sha(path) == item["sha256"], item["path"]
            for panel, item in manifest["ledgers"].items():
                raw = gzip.decompress((RESULTS / (panel + ".jsonl.gz")).read_bytes())
                assert digest(raw) == item["raw_sha256"]
                assert len(raw.splitlines()) == item["rows"]
            print(json.dumps({"verified_files":len(manifest["files"]), "verified_ledgers":len(manifest["ledgers"])}))
            return

        build = json.loads((RESULTS / "build/receipt.json").read_text())
        expected_tree = git("rev-parse", SOURCE + "^{tree}").strip().decode()
        assert git("rev-parse", LOCAL_SOURCE + "^{tree}").strip().decode() == expected_tree
        source_checks = []
        for variant, record in build["variants"].items():
            for path, expected in record["inputs"].items():
                revision = F8 if variant == "parent" and not path.startswith("research/tail-stability-round9/") else SOURCE
                actual = digest(git("show", revision + ":" + path))
                assert actual == expected, (variant, path)
                if variant == "candidate":
                    assert sha(REPO / path) == expected, path
                source_checks.append({"variant":variant, "path":path, "revision":revision, "sha256":actual})
            assert sha(record["binary"]) == record["sha256"], variant
        runner_sha = sha(HERE / "run_campaign.py")
        assert digest(git("show", SOURCE + ":research/tail-stability-round9/run_campaign.py")) == runner_sha
        archive, calls, noop_calls, logical_keys = {}, 0, 0, 0
        for panel in PANELS:
            raw_path = RESULTS / (panel + ".jsonl")
            gz_path = RESULTS / (panel + ".jsonl.gz")
            data = raw_path.read_bytes() if raw_path.exists() else gzip.decompress(gz_path.read_bytes())
            rows = [json.loads(line) for line in data.splitlines()]
            plan = json.loads((RESULTS / (panel + "-plan.json")).read_text())
            assert len(rows) == len(plan)
            assert {r["run_id"] for r in rows} == {r["run_id"] for r in plan}
            for r in rows:
                assert r["status"] == "ok" and r["exit_code"] == 0
                assert r["source"]["runner_sha256"] == runner_sha
                assert r["source"]["repository_head"] in (SOURCE, LOCAL_SOURCE)
                m = r["measurement"]
                count = m["metrics"]["completed"]
                calls += count
                logical_keys += m["logical_keys_accessed"]
                noop_calls += count if m["config"]["engine"] == "noop" else 0
            if not gz_path.exists():
                gz_path.write_bytes(gzip.compress(data, compresslevel=9, mtime=0))
            assert gzip.decompress(gz_path.read_bytes()) == data
            archive[panel] = {"rows":len(rows), "raw_sha256":digest(data), "gzip_sha256":sha(gz_path),
                              "raw_bytes":len(data), "gzip_bytes":gz_path.stat().st_size}
        (RESULTS / "archive-progress.json").write_text(json.dumps(archive, indent=2) + "\n")
        subprocess.run(["python3", str(HERE / "summarize.py")], check=True, cwd=REPO)
        complete = json.loads((RESULTS / "completeness.json").read_text())
        assert complete["planned"] == complete["ok"] == 84
        assert not complete["missing"] and not complete["errors"]
        assert complete["measurement_api_calls"] == calls == 13860000
        assert noop_calls == 1350000 and logical_keys == complete["logical_keys"]
        patch = git("diff", F8, "--", "src/commit.rs", "src/durable.rs")
        assert (HERE / "checkpoint-io-release.patch").read_bytes() == patch
        profile = json.loads((RESULTS / "profiles/manifest.json").read_text())
        assert len(profile["runs"]) == 2
        assert profile["runner_sha256"] == sha(HERE / "profile.py")
        for run in profile["runs"]:
            assert run["binary_sha256"] == run["binary_sha256_after"] == build["variants"][run["variant"]]["sha256"]
            for stage in ("record", "events", "report", "script"):
                if stage in run:
                    assert run[stage]["owned_group_gone"]
        file_names = sorted(set(x.decode() for x in git("ls-files", "-cz", "--cached", "--others", "--exclude-standard", "--", str(HERE.relative_to(REPO)), "tests/u9_blocking_causes.rs").split(b"\0") if x))
        files, links = [], []
        published_names = set(file_names) | set(git("ls-files", "-z").decode().split("\0"))
        for name in file_names:
            path = REPO / name
            if path == destination or not path.is_file():
                continue
            assert "/target/" not in name and not name.endswith(".pyc"), name
            files.append({"path":name, "bytes":path.stat().st_size, "sha256":sha(path)})
            if path.suffix == ".md":
                for target in re.findall(r"\]\(([^)]+)\)", path.read_text()):
                    if "://" in target or target.startswith("#"):
                        continue
                    relative = target.split("#", 1)[0]
                    if relative:
                        linked = (path.parent / relative).resolve()
                        assert linked.exists(), (name, target)
                        if linked.is_file() and linked != destination:
                            assert str(linked.relative_to(REPO)) in published_names, (name, target, "not retained")
                        links.append({"document":name, "target":target})
        manifest = {"schema":"u9-final-evidence-v1", "source_revision":SOURCE,
                    "source_local_equivalent":LOCAL_SOURCE, "source_tree":expected_tree, "parent_revision":F8,
                    "source_checks":source_checks, "ledgers":archive, "planned":84, "ok":84,
                    "measurement_api_calls":calls, "noop_api_calls":noop_calls,
                    "real_engine_api_calls":calls-noop_calls, "logical_keys":logical_keys,
                    "profile_statuses":{r["variant"]:r["status"] for r in profile["runs"]},
                    "files":files, "retained_bytes":sum(f["bytes"] for f in files), "local_links":links,
                    "limits":["Manifest excludes itself to avoid a recursive hash.",
                              "Full trace CSVs, full perf.data and full stacks remain outside git; retention limits are disclosed.",
                              "Source, candidate correctness, and performance adoption are separate claims.",
                              "This is a new U9 cohort; historical U8 missing rows/profiles are unchanged."]}
        destination.write_text(json.dumps(manifest, indent=2) + "\n")
        print(json.dumps({"files":len(files), "retained_bytes":manifest["retained_bytes"], "links":len(links),
                          "calls":calls, "noop":noop_calls, "profiles":manifest["profile_statuses"]}))


if __name__ == "__main__":
    main()
