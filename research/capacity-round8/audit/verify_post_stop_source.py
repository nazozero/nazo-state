#!/usr/bin/env python3
"""Read-only post-stop identity check, never a replacement source_after.

The campaign argument may contain manifest.json/build-receipt.json or their
unchanged .json.gz forms. Current source, original ELF files, dependency source
directories and the frozen Git tree must all exist and match for a pass.
No runner, engine, compiler or other audit module is imported or executed.
"""
import argparse
import datetime
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_document(path):
    path = Path(path)
    if path.is_file():
        return path.read_bytes(), path
    packed = path.with_name(path.name + ".gz")
    return gzip.decompress(packed.read_bytes()), packed


def require(test, reason):
    if not test:
        raise AssertionError(reason)


def file_stat(path):
    s = path.stat()
    return {"device": s.st_dev, "inode": s.st_ino, "size": s.st_size,
            "mtime_ns": s.st_mtime_ns, "ctime_ns": s.st_ctime_ns}


def git(repo, *arguments):
    return subprocess.check_output(["git", *arguments], cwd=repo)


def verify(campaign, repo):
    self_path = Path(__file__).resolve()
    blob, manifest_path = read_document(campaign / "manifest.json")
    manifest = json.loads(blob)
    frozen = manifest["source_before"]
    receipt = frozen["build_receipt"]
    tracked = {"auditor": self_path, "manifest_storage": manifest_path,
               "runner": repo / "research/capacity-round8/run.py",
               "continuation_controller": repo / "research/capacity-round8/audit/continue_waiting.py"}
    before = {name: digest(path.read_bytes()) for name, path in tracked.items()}
    report = {"schema": 1, "status": "running", "scope": "post_stop_current_identity_only",
              "reviewer": "/root/experiment_review/post_stop_source", "started_utc": utc(),
              "campaign": str(campaign), "repository": str(repo),
              "manifest_sha256": digest(blob), "manifest_status": manifest["status"],
              "manifest_source_after_present": "source_after" in manifest,
              "frozen_git_head": frozen["git_head"], "frozen_git_tree": frozen["git_tree"],
              "tracked_sha256_before": before, "inputs": {}, "binaries": {}, "dependencies": {},
              "limits": ["This is a new post-stop observation, not the original controller's final verification.",
                         "No source_after is added to any campaign manifest.",
                         "Current identity equality does not complete the interrupted measurement plan."]}
    try:
        current_head = git(repo, "rev-parse", "HEAD").decode().strip()
        current_tree = git(repo, "rev-parse", "HEAD^{tree}").decode().strip()
        report["current_git_head"] = current_head
        report["current_git_tree"] = current_tree
        require(current_head == frozen["git_head"], "current HEAD differs from measurement HEAD")
        require(current_tree == frozen["git_tree"], "current tree differs from measurement tree")
        require(receipt["source_before"] == receipt["source_after"], "build sources differed before/after")
        report["build_sources_before_after_equal"] = True
        require(set(receipt["source_before"]).issubset(frozen["inputs"]), "build input set is not frozen")
        for relative, expected in receipt["source_before"].items():
            require(expected == frozen["inputs"][relative], "build and measurement input differ: " + relative)
        receipt_blob, receipt_path = read_document(campaign / "build-receipt.json")
        report["build_receipt"] = {"storage_path": str(receipt_path), "sha256": digest(receipt_blob)}
        require(digest(receipt_blob) == frozen["build_receipt_sha256"], "build receipt bytes changed")
        require(json.loads(receipt_blob) == receipt, "embedded build receipt differs")
        for relative, expected in frozen["inputs"].items():
            actual = digest((repo / relative).read_bytes())
            committed = digest(git(repo, "show", frozen["git_tree"] + ":" + relative))
            report["inputs"][relative] = {"expected": expected, "current": actual, "frozen_tree": committed}
            require(actual == committed == expected, "source byte mismatch: " + relative)
        for kind, binary in receipt["binaries"].items():
            path = Path(binary["path"])
            old_stat = file_stat(path)
            actual = digest(path.read_bytes())
            new_stat = file_stat(path)
            report["binaries"][kind] = {"path": str(path), "expected": binary["sha256"],
                                        "current": actual, "stat_before": old_stat, "stat_after": new_stat}
            require(actual == binary["sha256"], "ELF hash mismatch: " + kind)
            require(old_stat == new_stat, "ELF metadata changed during read: " + kind)
        cargo = Path(receipt["environment"]["CARGO_HOME"])
        report["dependency_source_root"] = str(cargo / "registry/src")
        for package, expected in receipt["dependencies"].items():
            name, version = package.rsplit("@", 1)
            matches = list((cargo / "registry/src").glob("*/" + name + "-" + version))
            require(len(matches) == 1, "missing or ambiguous dependency source: " + package)
            root = matches[0]
            paths = sorted(p for p in root.rglob("*")
                           if p.is_file() and "target" not in p.relative_to(root).parts)
            listing = "".join(str(p.relative_to(root)) + "\0" + digest(p.read_bytes()) + "\n"
                              for p in paths)
            observed = {"source": expected["source"], "files": len(paths),
                        "directory_content_sha256": digest(listing.encode())}
            report["dependencies"][package] = {"path": str(root), "expected": expected, "observed": observed}
            require(observed == expected, "dependency source mismatch: " + package)
        # Detect mutations during this bounded read; this is not a global lock.
        report["inputs_sha256_after"] = {p: digest((repo / p).read_bytes()) for p in frozen["inputs"]}
        require(report["inputs_sha256_after"] == frozen["inputs"], "input changed during post-stop check")
        report["binaries_sha256_after"] = {k: digest(Path(v["path"]).read_bytes()) for k, v in receipt["binaries"].items()}
        require(report["binaries_sha256_after"] == {k: v["sha256"] for k, v in receipt["binaries"].items()},
                "ELF changed during post-stop check")
        require(git(repo, "rev-parse", "HEAD").decode().strip() == current_head, "HEAD changed during check")
        after_blob, _ = read_document(campaign / "manifest.json")
        require(after_blob == blob, "manifest bytes changed during post-stop check")
        report["tracked_sha256_after"] = {name: digest(path.read_bytes()) for name, path in tracked.items()}
        require(report["tracked_sha256_after"] == before, "tracked script or manifest changed during check")
        report.update(status="passed_post_stop_identity", source_inputs_verified=len(frozen["inputs"]),
                      binary_files_verified=len(receipt["binaries"]),
                      dependency_packages_verified=len(receipt["dependencies"]),
                      dependency_files_verified=sum(x["files"] for x in receipt["dependencies"].values()))
    except Exception as error:
        report.update(status="failed", error=f"{type(error).__name__}: {error}")
    report["finished_utc"] = utc()
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    report = verify(args.campaign.resolve(), args.repo.resolve())
    report["command"] = [sys.executable, "-B", str(Path(__file__).resolve()), str(args.campaign.resolve()),
                         "--repo", str(args.repo.resolve()), "--output", str(args.output.resolve())]
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({k: report[k] for k in ("status", "started_utc", "finished_utc", "manifest_sha256")}
                     | {"output": str(args.output.resolve()), "error": report.get("error")}, indent=2))
    return 0 if report["status"] == "passed_post_stop_identity" else 1


if __name__ == "__main__":
    raise SystemExit(main())
