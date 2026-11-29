#!/usr/bin/env python3
"""Build or verify the final evidence package; does not run experiments."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
REL = ROOT.relative_to(REPO).as_posix()
DESTINATION = ROOT / "FINAL_INTEGRITY.json"
WORKFLOW = ".github/workflows/issue34-minimum-storage.yml"
MAIN = "306d40af3cbf2fa591ddc7735064078ce2000903"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=REPO)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def snapshot():
    mapping = json.loads((ROOT / "SOURCE_MAPPING.json").read_text())
    for commit in (mapping["local_measured_source"], mapping["published_source"]):
        assert git("rev-parse", f"{commit}^{{tree}}").decode().strip() == mapping["identical_tree"]
    payload = (ROOT / mapping["original_commit_payload"]).read_bytes()
    assert sha(payload) == mapping["payload_sha256"]
    assert git("hash-object", "-t", "commit", str(ROOT / mapping["original_commit_payload"])).decode().strip() == mapping["local_measured_source"]
    assert not git("diff", "--name-only", MAIN, "--", "src", "tests", "Cargo.toml", "Cargo.lock").strip()

    manifests = [json.loads((ROOT / "results" / c / "manifest.json").read_text()) for c in
                 ("c1-storage-and-engine", "c2-logical-and-allocation")]
    for manifest in manifests:
        assert manifest["accepted"] and manifest["status"] == "complete"
        assert manifest["source"] == mapping["local_measured_source"]
        for name, digest in manifest["source_sha256"].items():
            assert sha((REPO / name).read_bytes()) == digest
    assert manifests[0]["source_sha256"] == manifests[1]["source_sha256"]
    for name in ("C1_INDEPENDENT_AUDIT.json", "C2_ROOT_AUDIT.json"):
        assert json.loads((ROOT / "review" / name).read_text())["passed"]
    for name in ("FINAL_REPORT_REVIEW.md", "FINAL_DESIGN_REVIEW.md", "HANDOFF_TO_F.md"):
        assert (ROOT / ("review/" + name if name.startswith("FINAL_") else name)).is_file()

    paths = sorted(set(p.decode() for p in git("ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", REL, WORKFLOW).split(b"\0") if p))
    files = []
    for name in paths:
        if name == DESTINATION.relative_to(REPO).as_posix():
            continue
        data = (REPO / name).read_bytes()
        files.append(dict(path=name, bytes=len(data), sha256=sha(data)))
    return dict(schema=1, scope="Q7 research package and its CI workflow; this manifest excludes itself",
                restored_q6="dcd79a70eea2dbd3939fddb242e87d7d79342efc",
                original_measured_source=mapping["local_measured_source"],
                published_equivalent_source=mapping["published_source"],
                identical_source_tree=mapping["identical_tree"],
                production_sources_unchanged_relative_to=MAIN,
                source_bindings=len(manifests[0]["source_sha256"]),
                accepted_timing_processes=403, accepted_count_processes=31,
                accepted_rows=6627, histogram_samples_including_clock_controls=32505856,
                files=len(files), bytes=sum(f["bytes"] for f in files), artifacts=files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    current = snapshot()
    if args.verify:
        assert current == json.loads(DESTINATION.read_text())
    else:
        DESTINATION.write_text(json.dumps(current, indent=2) + "\n")
    print(json.dumps(dict(verified=args.verify, files=current["files"], bytes=current["bytes"], source_bindings=current["source_bindings"])))


if __name__ == "__main__":
    main()
