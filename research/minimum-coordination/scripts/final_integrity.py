#!/usr/bin/env python3
"""Check packaging/source integrity; never build or rerun the experiment."""

import hashlib
import json
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[3]
PACKAGE = Path("research/minimum-coordination")
SOURCE = "5caadf003f938fecbd262fdb0e618f2c823fde15"
PARENT = "2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9"
OUTPUT = PACKAGE / "review/FINAL_INTEGRITY.json"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_json(path):
    return json.loads((ROOT / PACKAGE / path).read_text())


def check_hashes(mapping, prefix=Path("")):
    for path, expected in mapping.items():
        assert digest((ROOT / prefix / path).read_bytes()) == expected, path


def main():
    campaign = read_json("results/campaign/receipt.json")
    admission = read_json("harness/ADMISSION.json")
    audit = read_json("review/CAMPAIGN_AUDIT.json")
    adoption = read_json("adoption/VALIDATION.json")
    packing = read_json("results/campaign/PACKING.json")
    assert campaign["source_commit"] == SOURCE
    assert campaign["source_tree"] == git("rev-parse", SOURCE + "^{tree}").decode().strip()
    assert campaign["complete"] and campaign["failures"] == 0
    assert campaign["processes_completed"] == campaign["processes_expected"] == 390
    check_hashes(campaign["sources"])
    for path, expected in campaign["sources"].items():
        assert digest(git("show", SOURCE + ":" + path)) == expected, path
    check_hashes(admission["source_sha256"])
    check_hashes(audit["input_sha256"], PACKAGE / "results/campaign")
    assert digest((ROOT / PACKAGE / "review/audit_campaign.py").read_bytes()) == audit["auditor_sha256"]
    assert digest((ROOT / PACKAGE / "harness/ADMISSION.json").read_bytes()) == audit["admission_sha256"]
    check_hashes(adoption["source_sha256"])
    assert digest((ROOT / PACKAGE / "adoption/REVIEW.md").read_bytes()) == adoption["review_sha256"]
    assert adoption["passed"] and all(x["exit_code"] == 0 for x in adoption["validations"])
    assert audit["status"] == "passed"
    final_review = (ROOT / PACKAGE / "review/FINAL_CLAIMS_REVIEW.md").read_text()
    for filename in ["REPORT.zh_CN.md", "F_HANDOFF.md", "MEASUREMENTS.md"]:
        assert digest((ROOT / PACKAGE / filename).read_bytes()) in final_review, filename
    assert packing["stdout_count"] == 390
    assert digest((ROOT / PACKAGE / "results/campaign" / packing["archive"]).read_bytes()) == packing["archive_sha256"]

    changed = git("diff", "--name-only", PARENT, "--").decode().splitlines()
    assert all(p.startswith(str(PACKAGE) + "/") for p in changed), changed
    files = sorted(set(p for p in git("ls-files", "--cached", "--others", "--exclude-standard", "-z", str(PACKAGE)).decode().split("\0") if p))
    assert not any("/target/" in p or p.endswith(".gz") or "/campaign/raw/" in p for p in files)
    checked_links = 0
    for filename in files:
        if not filename.endswith(".md"):
            continue
        path = ROOT / filename
        for target in re.findall(r"\[[^\]]*\]\(([^)\s]+)\)", path.read_text()):
            if "://" in target or target.startswith("#"):
                continue
            target = target.split("#", 1)[0]
            assert (path.parent / target).exists(), (filename, target)
            checked_links += 1

    artifacts = {
        p: {"sha256": digest((ROOT / p).read_bytes()), "bytes": (ROOT / p).stat().st_size}
        for p in files if p != str(OUTPUT)
    }
    result = {
        "passed": True,
        "scope": "Packaging/source integrity only; existing numerical and semantic audits are bound by hashes, not rerun or upgraded.",
        "restored_parent": PARENT,
        "measured_source": SOURCE,
        "measured_source_tree": campaign["source_tree"],
        "campaign_sources_checked": len(campaign["sources"]),
        "admission_sources_checked": len(admission["source_sha256"]),
        "all_changes_confined_to": str(PACKAGE),
        "relative_markdown_links_checked": checked_links,
        "artifact_count_excluding_this_receipt": len(artifacts),
        "artifact_bytes_excluding_this_receipt": sum(v["bytes"] for v in artifacts.values()),
        "artifacts": artifacts,
        "final_patch_has_timed_performance_claim": False,
        "main_merge_performed": False,
        "receipt_excludes_itself": True,
    }
    (ROOT / OUTPUT).write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({k: v for k, v in result.items() if k != "artifacts"}, ensure_ascii=False))


if __name__ == "__main__":
    main()
