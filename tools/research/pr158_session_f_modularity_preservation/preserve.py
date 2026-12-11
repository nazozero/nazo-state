#!/usr/bin/env python3
"""Preserve two immutable Actions artifacts by native files; never build or benchmark."""
from __future__ import annotations

import argparse
import copy
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile

REPOSITORY = "nazozero/nazo-state"
BRANCH = "research/pr158-session-f-modularity-evidence-20261211"
PREFIX = Path("research/pr158-session-f/20261211/modularity")
PLAN = PREFIX / "native-preservation-plan.json"
MANIFEST = Path("docs/convergence/source-manifest.json")
API = "https://api.github.com/repos/" + REPOSITORY


def now():
    return datetime.now(timezone.utc).isoformat()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


class SafeRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, new_url):
        require(urllib.parse.urlsplit(new_url).scheme == "https", "non-HTTPS download redirect")
        redirected = super().redirect_request(request, response, code, message, headers, new_url)
        if redirected is not None:
            # Signed storage redirects do not receive the repository token.
            redirected.remove_header("Authorization")
        return redirected


class Download:
    def __init__(self, token):
        self.token = token
        self.opener = urllib.request.build_opener(SafeRedirect())

    def request(self, url):
        require(url.startswith(API + "/actions/"), "request outside frozen repository Actions API")
        request = urllib.request.Request(url, headers={
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "nazo-state-session-f-native-preservation",
        })
        request.add_unredirected_header("Authorization", "Bearer " + self.token)
        return self.opener.open(request, timeout=90)

    def json(self, url):
        with self.request(url) as response:
            data = response.read((2 << 20) + 1)
        require(len(data) <= 2 << 20, "oversized Actions JSON metadata")
        return json.loads(data)

    def file(self, url, target, *, expected_bytes=None, expected_sha=None, limit):
        started = now()
        reused = target.exists()
        final_host = None
        if not reused:
            target.parent.mkdir(parents=True, exist_ok=True)
            partial = target.with_name(target.name + ".partial")
            require(not partial.exists(), "previous incomplete download exists: " + str(partial))
            length = 0
            with self.request(url) as response, partial.open("xb") as output:
                final_host = urllib.parse.urlsplit(response.url).hostname
                for block in iter(lambda: response.read(1 << 20), b""):
                    length += len(block)
                    require(length <= limit, "download exceeds frozen byte bound")
                    output.write(block)
            candidate = partial
        else:
            candidate = target
        length = candidate.stat().st_size
        digest = sha_file(candidate)
        require(expected_bytes is None or length == expected_bytes,
                f"download byte count mismatch: observed={length} expected={expected_bytes}")
        require(expected_sha is None or digest == expected_sha,
                f"download SHA-256 mismatch: observed={digest} expected={expected_sha}")
        require(length <= limit, "existing file exceeds frozen byte bound")
        if not reused:
            candidate.rename(target)
        return {
            "api_url": url, "path": str(target), "bytes": length, "sha256": digest,
            "started_at": started, "completed_at": now(), "reused_verified_file": reused,
            "redirect_final_host": final_host,
        }


def check_archive(path, expected):
    require(path.stat().st_size == expected["zip_bytes"], "archive byte count mismatch")
    require(sha_file(path) == expected["zip_sha256"], "archive SHA-256 mismatch")
    with zipfile.ZipFile(path) as archive:
        entries = archive.infolist()
        names = [entry.filename for entry in entries]
        require(len(names) == len(set(names)) == expected["zip_members"], "archive member identity mismatch")
        require(sum(entry.file_size for entry in entries) == expected["uncompressed_bytes"], "archive expanded byte count mismatch")
        require(archive.testzip() is None, "archive CRC check failed")
    return {
        "bytes": path.stat().st_size, "sha256": expected["zip_sha256"],
        "members": len(names), "unique_names": True,
        "uncompressed_bytes": expected["uncompressed_bytes"], "all_member_crc_valid": True,
        "extracted": False,
    }


def git(repo, *arguments):
    return subprocess.check_output(["git", "-C", str(repo), *arguments], text=True).strip()


def check_inputs(repo, plan):
    require(plan["repository"] == REPOSITORY and plan["branch"] == BRANCH, "wrong preservation plan target")
    require(plan["run_id"] == 48788762120, "wrong original workflow run")
    require([attempt["artifact_id"] for attempt in plan["attempts"]] == [16524982466, 16527475275], "wrong frozen artifact order")
    for relative, expected in plan["text_inputs"].items():
        path = repo / relative
        require(path.is_file() and not path.is_symlink(), "missing ordinary text input: " + relative)
        require(path.stat().st_size == expected["bytes"] and sha_file(path) == expected["sha256"], "text input changed: " + relative)
    for source in (plan["product"], plan["study"]):
        require(git(repo, "rev-parse", source["commit"] + "^{tree}") == source["tree"], "frozen source tree mismatch")


def run_review(repo, expected, output):
    output.mkdir(parents=True, exist_ok=True)
    attempt = repo / PREFIX / ("attempt-" + str(expected["attempt"]))
    archive = attempt / "raw/original.zip"
    report = output / "review.json"
    if expected["attempt"] == 1:
        command = [sys.executable, "-B", str(attempt / "review_raw.py"),
                   "--archive", str(archive), "--repo", str(repo), "--output", str(report)]
        historical = json.loads((attempt / "audit-result.json").read_text())
    else:
        command = [sys.executable, "-B", str(attempt / "review.py"), str(archive), str(report), str(repo)]
        historical = json.loads((attempt / "report.json").read_text())
    environment = dict(os.environ)
    environment.pop("GH_TOKEN", None)
    environment.pop("GITHUB_TOKEN", None)
    environment["PYTHONDONTWRITEBYTECODE"] = "1"
    write_json(output / "command.json", {"argv": command, "cwd": str(repo), "started_at": now()})
    with (output / "stdout.log").open("wb") as stdout, (output / "stderr.log").open("wb") as stderr:
        completed = subprocess.run(command, cwd=repo, env=environment, stdout=stdout, stderr=stderr, timeout=300)
    require(completed.returncode == 0, "independent review failed for attempt " + str(expected["attempt"]))
    actual = json.loads(report.read_text())
    left, right = copy.deepcopy(actual), copy.deepcopy(historical)
    if expected["attempt"] == 1:
        require(actual["audit_passed"] and not actual["experiment_passed"], "attempt 1 experimental failure was lost")
        require(actual["checks"] == 4889, "attempt 1 review count changed")
    else:
        require(actual["success"] and not actual["errors"] and actual["checks_total"] == 12201, "attempt 2 review contract changed")
        left["archive"].pop("path")
        right["archive"].pop("path")
    require(left == right, "independent replay differs from retained historical review")
    return {
        "exit_code": completed.returncode, "report": str(report.relative_to(repo)),
        "historical_report_equal": True, "normalization": "archive.path only" if expected["attempt"] == 2 else "none",
        "checks": expected["review_checks"], "performance_rerun": False, "completed_at": now(),
    }


def update_manifest(repo):
    path = repo / MANIFEST
    manifest = json.loads(path.read_text())
    raw = subprocess.check_output(["git", "-C", str(repo), "ls-files", "-z", "--cached", "--others", "--exclude-standard"])
    files = sorted({relative.decode() for relative in raw.split(b"\0") if relative})
    frozen = {}
    for relative in files:
        file = repo / relative
        if relative == str(MANIFEST):
            continue
        require(not file.is_symlink(), "source manifest cannot contain a symlink")
        if file.is_file():
            frozen[relative] = {"bytes": file.stat().st_size, "sha256": sha_file(file)}
    manifest["files"] = frozen
    write_json(path, manifest)
    return len(frozen)


def check_output_paths(repo):
    changed = subprocess.check_output(["git", "-C", str(repo), "diff", "--name-only", "-z"])
    added = subprocess.check_output(["git", "-C", str(repo), "ls-files", "--others", "--exclude-standard", "-z"])
    for path in {value.decode() for value in (changed + added).split(b"\0") if value}:
        require(path == str(MANIFEST) or path.startswith(str(PREFIX) + "/"),
                "preservation changed a file outside its evidence scope: " + path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--diagnostics", type=Path, required=True)
    args = parser.parse_args()
    repo = args.repo.resolve()
    args.diagnostics.mkdir(parents=True, exist_ok=True)
    summary = {"started_at": now(), "success": False, "downloads": [], "reviews": []}
    try:
        require(os.environ.get("GITHUB_REPOSITORY") == REPOSITORY, "wrong Actions repository")
        require(os.environ.get("GITHUB_REF_NAME") == BRANCH, "wrong Actions branch")
        run_id = os.environ["GITHUB_RUN_ID"]
        attempt_id = os.environ["GITHUB_RUN_ATTEMPT"]
        require(run_id.isdecimal() and attempt_id.isdecimal(), "invalid preservation run identity")
        token = os.environ.get("GH_TOKEN")
        require(bool(token), "GH_TOKEN is required in the isolated runner")
        plan = json.loads((repo / PLAN).read_text())
        check_inputs(repo, plan)
        summary["input_commit"] = git(repo, "rev-parse", "HEAD")
        receipt_root = repo / PREFIX / "native-preservation" / ("run-" + run_id + "-attempt-" + attempt_id)
        require(not receipt_root.exists(), "receipt directory already exists; immutable attempt will not be overwritten")
        receipt_root.mkdir(parents=True)
        downloader = Download(token)
        for expected in plan["attempts"]:
            number = expected["attempt"]
            receipt = receipt_root / ("attempt-" + str(number))
            receipt.mkdir()
            raw = repo / PREFIX / ("attempt-" + str(number)) / "raw"
            artifact = downloader.json(API + "/actions/artifacts/" + str(expected["artifact_id"]))
            write_json(receipt / "artifact-metadata.json", artifact)
            require(artifact["id"] == expected["artifact_id"] and artifact["name"] == expected["artifact_name"]
                    and not artifact["expired"], "wrong or expired original artifact")
            require(artifact["size_in_bytes"] == expected["zip_bytes"] and artifact["digest"] == "sha256:" + expected["zip_sha256"], "original artifact metadata changed")
            require(artifact["workflow_run"]["id"] == plan["run_id"] and artifact["workflow_run"]["head_sha"] == plan["study"]["commit"], "artifact workflow identity changed")
            archive_receipt = downloader.file(
                API + "/actions/artifacts/" + str(expected["artifact_id"]) + "/zip",
                raw / "original.zip", expected_bytes=expected["zip_bytes"],
                expected_sha=expected["zip_sha256"], limit=expected["zip_bytes"],
            )
            write_json(receipt / "archive-download.json", archive_receipt)
            write_json(receipt / "archive-integrity.json", check_archive(raw / "original.zip", expected))
            summary["downloads"].append({"attempt": number, "archive": archive_receipt})
            job = downloader.json(API + "/actions/jobs/" + str(expected["job_id"]))
            write_json(receipt / "job-metadata.json", job)
            require(job["id"] == expected["job_id"] and job["run_id"] == plan["run_id"] and job["run_attempt"] == number, "original job identity mismatch")
            require(job["head_sha"] == plan["study"]["commit"] and job["conclusion"] == expected["job_conclusion"], "original job outcome mismatch")
            log_receipt = downloader.file(
                API + "/actions/jobs/" + str(expected["job_id"]) + "/logs",
                raw / "original-job.log", expected_bytes=expected.get("decoded_log_bytes"),
                expected_sha=expected.get("decoded_log_sha256"), limit=16 << 20,
            )
            write_json(receipt / "job-log-download.json", log_receipt)
            summary["downloads"][-1]["job_log"] = log_receipt
            summary["reviews"].append(run_review(repo, expected, receipt / "audit-replay"))
        check_inputs(repo, plan)
        check_output_paths(repo)
        summary.update({"success": True, "completed_at": now(), "original_experiments_changed": False,
                        "built_or_executed_archived_binaries": False, "archive_reconstruction": False,
                        "publication": "Native Git commit, normal push and remote verification follow in the workflow; this receipt describes verified files before that publication."})
        write_json(receipt_root / "result.json", summary)
        summary["manifest_files"] = update_manifest(repo)
        write_json(args.diagnostics / "result.json", summary)
        print(json.dumps({"success": True, "attempts": 2, "manifest_files": summary["manifest_files"], "receipts": str(receipt_root.relative_to(repo))}))
        return 0
    except Exception as error:
        # Do not write an expiring signed redirect URL or a credential to logs.
        details = {"type": type(error).__name__}
        if isinstance(error, urllib.error.HTTPError):
            details.update({"status": error.code, "host": urllib.parse.urlsplit(error.url).hostname})
        elif isinstance(error, (ValueError, KeyError, AssertionError)):
            details["message"] = str(error)
        summary.update({"success": False, "completed_at": now(), "failure": details})
        write_json(args.diagnostics / "result.json", summary)
        print(json.dumps({"success": False, "failure": details}), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
