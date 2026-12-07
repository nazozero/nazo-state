"""Recover the original Actions ZIPs and index every member by SHA-256."""
import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from zipfile import ZipFile

REPO = "nazozero/nazo-state"
PREFIX = "research/full-path-after-137/receipts/hosted"
FROZEN = "dbfa80008352e31cea75b6faea7345abd93a4205"
RUNS = {
    "stage-1": (47849851210, "0978db31f722fdb91ce2375c1a67f10c48b71f32"),
    "stage-2": (47851225618, "c4fc0f1decef3288b3e1d0fa18997e2d1ade87ac"),
    "frozen": (47852324070, FROZEN),
    "arrival-repeats": (47855269292, "0365469fc84413e0c034b3e808201f58f1c84462"),
    "correctness": (47852323983, FROZEN),
    "native-intel": (47857135953, "0ef29df260fef99d8642fec3798c479c0efbcfc0"),
}
COMMON = "peers sync-peers embedded arrival writer memory write sync embedded-soak".split()

def api(path):
    return json.loads(subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}"]))

def digest(data):
    return hashlib.sha256(data).hexdigest()

def materialize(root):
    index = {}
    for label, (run, head) in RUNS.items():
        stage = root / label
        stage.mkdir(parents=True, exist_ok=True)
        run_meta = api(f"actions/runs/{run}")
        assert run_meta["head_sha"] == head and run_meta["status"] == "completed"
        jobs = api(f"actions/runs/{run}/jobs?per_page=100")
        assert len(jobs["jobs"]) == jobs["total_count"]
        (stage / "jobs.json").write_text(json.dumps(jobs["jobs"], indent=1) + "\n")
        catalog = api(f"actions/runs/{run}/artifacts?per_page=100")
        artifacts = catalog["artifacts"]
        assert len(artifacts) == catalog["total_count"]
        if label.startswith("stage") or label == "frozen":
            expected = {"composite-" + name for name in COMMON}
            if label != "stage-1":
                expected.update(["composite-hot-sync", "composite-interop"])
        elif label == "arrival-repeats":
            expected = {"arrival-first", "arrival-second"}
        elif label == "correctness":
            expected = {f"directory-sync-{run}-1"}
        else:
            expected = set()
        assert {a["name"] for a in artifacts} == expected
        entries = {}
        for a in artifacts:
            assert a["workflow_run"]["id"] == run and a["workflow_run"]["head_sha"] == head
            name = a["name"]
            output = stage / (name + ".zip")
            with output.open("wb") as f:
                subprocess.run(["gh", "api", f"repos/{REPO}/actions/artifacts/{a['id']}/zip"], stdout=f, check=True)
            raw = output.read_bytes()
            assert len(raw) == a["size_in_bytes"] and "sha256:" + digest(raw) == a["digest"]
            with ZipFile(output) as archive:
                assert len(set(archive.namelist())) == len(archive.namelist())
                members = {i.filename: digest(archive.read(i)) for i in archive.infolist() if not i.is_dir()}
                if label not in {"correctness", "native-intel"}:
                    tested = FROZEN if label == "arrival-repeats" else head
                    assert archive.read("revision.txt").decode().splitlines()[0] == tested
            entries[name] = {"artifact": a["id"], "zip_bytes": len(raw), "sha256": digest(raw), "members": members}
        index[label] = {"run": run, "head": head, "conclusion": run_meta["conclusion"], "artifacts": entries}
    (root / "index.json").write_text(json.dumps(index, indent=1, sort_keys=True) + "\n")

def register(root):
    # Create content-addressed Git objects only. A separate, head-checked commit attaches them to the PR.
    for f in sorted(p for p in root.rglob("*") if p.is_file()):
        remote_path = PREFIX + "/" + f.relative_to(root).as_posix()
        raw = f.read_bytes()
        oid = subprocess.check_output(["git", "hash-object", str(f)], text=True).strip()
        import base64
        payload = json.dumps({"encoding": "base64", "content": base64.b64encode(raw).decode()}).encode()
        result = json.loads(subprocess.check_output(["gh", "api", "-X", "POST", f"repos/{REPO}/git/blobs", "--input", "-"], input=payload))
        assert result["sha"] == oid
        print("ARCHIVE_FILE " + json.dumps([remote_path, oid, len(raw), digest(raw)]), flush=True)

if __name__ == "__main__":
    import sys
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--register", action="store_true")
    args = parser.parse_args()
    materialize(args.output)
    if args.register:
        register(args.output)
