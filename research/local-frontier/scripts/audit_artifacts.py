#!/usr/bin/env python3
"""Check fixed evidence and current research artifacts; never run a benchmark."""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[3]
AREA = pathlib.Path("research/local-frontier")
MAIN = "306d40af3cbf2fa591ddc7735064078ce2000903"
PARENT = "94f52885509d9a7ae08798ee3c8f7d790ca2bac7"
CAMPAIGNS = (
    ("results/campaign", "987f4b4e1b7fcd80739bcd702642e61c311b71d0",
     "review/measurement_audit.json", "review/independent_measurement_audit.py", 336),
    ("inline-harness/results/campaign", "98466791c8bf957151604f7786b564a4ac48e89e",
     "review/inline_measurement_audit.json", "review/independent_inline_audit.py", 108),
)


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=ROOT)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def blob(ref: str, path: pathlib.Path | str) -> bytes:
    return git("show", f"{ref}:{path}")


def read_json(path: pathlib.Path) -> dict:
    return json.loads((ROOT / path).read_bytes())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-local-binaries", action="store_true")
    parser.add_argument("--out", type=pathlib.Path,
                        default=ROOT / AREA / "results/final-audit.json")
    args = parser.parse_args()
    changed = git("diff", "--name-only", PARENT).decode().splitlines()
    untracked = git("ls-files", "--others", "--exclude-standard").decode().splitlines()
    assert all(p.startswith(str(AREA) + "/") for p in changed + untracked), "scope changed"
    assert not git("diff", "--name-only", MAIN, "--", "src", "docs", "Cargo.toml", "Cargo.lock"), "Baseline changed"
    tracked = git("ls-files", str(AREA)).decode().splitlines()
    assert not any("/target/" in p or "/__pycache__/" in p for p in tracked)
    evidence = []
    for directory, fixed_data, audit_path, audit_source, expected in CAMPAIGNS:
        base = AREA / directory
        receipt = read_json(base / "receipt.json")
        audit = read_json(AREA / audit_path)
        assert receipt["complete"] and receipt["completed_processes"] == expected
        assert audit["status"] == "pass" and audit["processes"] == expected
        assert audit["source_commit"] == receipt["source_commit"]
        assert sha((ROOT / AREA / audit_source).read_bytes()) == audit["audit_source_sha256"]
        sizes = {}
        for name in ("receipt.json", "raw.jsonl", "summary.csv", "audit.json"):
            path = base / name
            data = (ROOT / path).read_bytes()
            assert data == blob(fixed_data, path), f"fixed data changed: {path}"
            sizes[name] = len(data)
            if name in ("raw.jsonl", "summary.csv"):
                field = "raw_sha256" if name == "raw.jsonl" else "summary_sha256"
                assert sha(data) == receipt[field] == audit[field]
        for path, expected_sha in receipt["source_sha256"].items():
            assert sha((ROOT / path).read_bytes()) == expected_sha, f"source changed: {path}"
            assert sha(blob(receipt["source_commit"], path)) == expected_sha
        binary_checked = False
        if args.check_local_binaries:
            assert sha(pathlib.Path(receipt["binary"]).read_bytes()) == receipt["binary_sha256"]
            binary_checked = True
        evidence.append({"directory": str(base), "source_commit": receipt["source_commit"],
                         "data_commit": fixed_data, "processes": expected,
                         "source_hashes": len(receipt["source_sha256"]),
                         "binary_sha256": receipt["binary_sha256"],
                         "local_binary_checked": binary_checked,
                         "fixed_bundle_bytes": sum(sizes.values())})
    models = []
    for result, source in (("projected-permission", "projected_permissions"),
                           ("ttl-projection", "ttl_projection"),
                           ("installer-closure", "installer_closure")):
        data = read_json(AREA / "results" / f"{result}-model.json")
        assert data["source_sha256"] == sha((ROOT / AREA / "models" / f"{source}.py").read_bytes())
        positives = data["positive"] if isinstance(data["positive"], list) else [data["positive"]]
        negatives = data["negative"] if isinstance(data["negative"], list) else [data["negative"]]
        assert all(p["violations"] == 0 for p in positives)
        assert all(p.get("error") or p.get("violation") for p in negatives)
        models.append({"model": result, "states": sum(p["states"] for p in positives),
                       "transitions": sum(p["transitions"] for p in positives),
                       "negative_witnesses": len(negatives)})
    verification = read_json(AREA / "inline-prototype/VERIFICATION.json")
    for name, expected_sha in verification["source_sha256"].items():
        assert sha((ROOT / AREA / "inline-prototype" / name).read_bytes()) == expected_sha
    assert all(c["exit_code"] == 0 for c in verification["executed_commands"])
    for required in ("REPORT.zh_CN.md", "review/FINAL_REPORT_REVIEW.md",
                     "review/INLINE_MEASUREMENT_REVIEW.md", "sources/INLINE_MEASUREMENT_REPORT.md"):
        assert (ROOT / AREA / required).is_file(), f"missing final artifact: {required}"
    files = sorted(set(git("ls-files", "--cached", "--others", "--exclude-standard",
                           str(AREA)).decode().splitlines()))
    files = [p for p in files if (ROOT / p).resolve() != args.out.resolve()]
    manifest = {p: sha((ROOT / p).read_bytes()) for p in files}
    local_links = 0
    for p in files:
        if not p.endswith(".md"):
            continue
        for link in re.findall(r"\]\(([^)]+)\)", (ROOT / p).read_text()):
            if re.match(r"[a-zA-Z][a-zA-Z0-9+.-]*:", link) or link.startswith("#"):
                continue
            target = (ROOT / p).parent / link.split("#", 1)[0]
            assert target.exists() or target.resolve() == args.out.resolve(), f"broken link: {p}: {link}"
            local_links += 1
    result = {"status": "pass", "scope": "fixed artifact/source/data integrity; no new timing, native test or memory-safety proof",
              "observed_head_before_final_report_commit": git("rev-parse", "HEAD").decode().strip(),
              "baseline_commit": MAIN, "parent_commit": PARENT,
              "changes_confined_to": str(AREA), "production_source_unchanged": True,
              "no_tracked_build_artifacts": True, "campaigns": evidence,
              "formal_processes": sum(e["processes"] for e in evidence),
              "models": models, "local_markdown_links_checked": local_links,
              "artifact_files": len(manifest), "artifact_sha256": manifest,
              "limits": ["Previously executed tests and numeric audits are bound, not rerun.",
                         "No individual latency samples or weak-memory certification are claimed.",
                         "This receipt excludes its own hash and records the working tree before final commit."]}
    args.out.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({k: result[k] for k in ("status", "formal_processes", "artifact_files", "local_markdown_links_checked")}))


if __name__ == "__main__":
    main()
