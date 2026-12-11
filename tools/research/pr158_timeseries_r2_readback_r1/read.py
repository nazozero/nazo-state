#!/usr/bin/env python3
"""Read one fixed GitHub artifact, validate every ZIP body, never execute it."""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import stat
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile

REPO = "nazozero/nazo-state"
API = "https://api.github.com/repos/" + REPO + "/actions/artifacts/"

def require(value, message):
    if not value:
        raise ValueError(message)

def sha(data):
    return hashlib.sha256(data).hexdigest()

def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None

def get_api(url):
    token = os.environ.get("ARTIFACT_READ_TOKEN")
    require(bool(token), "read-only artifact credential missing")
    request = urllib.request.Request(url, headers={
        "Authorization": "Bearer " + token,
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "pr158-readonly-evidence-review",
    })
    return urllib.request.build_opener(NoRedirect()).open(request, timeout=60)

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--id", type=int, required=True)
    p.add_argument("--run", type=int, required=True)
    p.add_argument("--head", required=True)
    p.add_argument("--bytes", type=int, required=True)
    p.add_argument("--sha256", required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--inspect", action="store_true")
    a = p.parse_args()
    a.output = a.output.resolve()
    require(not a.output.exists(), "output must be new")
    require(a.bytes > 0 and a.bytes <= 512 * 1024 * 1024, "ZIP size outside fixed small-evidence budget")
    a.output.mkdir(parents=True)
    receipt = {"schema": "pr158-fixed-artifact-readonly-acquisition-r1",
               "complete": False, "artifact_id": a.id, "run_id": a.run, "head": a.head,
               "expected_zip": {"bytes": a.bytes, "sha256": a.sha256},
               "product_executions": 0, "compiler_executions": 0, "members": {}}
    try:
        with get_api(API + str(a.id)) as response:
            metadata = json.load(response)
        require(metadata["id"] == a.id and metadata["size_in_bytes"] == a.bytes
                and metadata["digest"] == "sha256:" + a.sha256 and not metadata["expired"],
                "artifact metadata differs from fixed identity")
        require(metadata["workflow_run"]["id"] == a.run
                and metadata["workflow_run"]["head_sha"] == a.head,
                "artifact source/run differs")
        receipt["metadata"] = {k: metadata[k] for k in
                               ("id", "name", "size_in_bytes", "digest", "created_at", "expires_at", "workflow_run")}
        try:
            get_api(API + str(a.id) + "/zip")
            raise ValueError("expected explicit artifact redirect")
        except urllib.error.HTTPError as redirect:
            require(redirect.code in (301, 302, 303, 307, 308), "artifact endpoint did not return a redirect")
            location = redirect.headers["Location"]
            redirect.close()
        parsed = urllib.parse.urlsplit(location)
        require(parsed.scheme == "https" and parsed.hostname and not parsed.username
                and not parsed.password, "invalid artifact download destination")
        # No Authorization header or credential is sent to the storage URL.
        request = urllib.request.Request(location, headers={"User-Agent": "pr158-readonly-evidence-review"})
        size, h = 0, hashlib.sha256()
        zip_path = a.output / "original.zip"
        with urllib.request.urlopen(request, timeout=60) as response, zip_path.open("xb") as stream:
            for chunk in iter(lambda: response.read(1024 * 1024), b""):
                size += len(chunk)
                require(size <= a.bytes, "download exceeds fixed ZIP size")
                h.update(chunk)
                stream.write(chunk)
        require(size == a.bytes and h.hexdigest() == a.sha256, "complete ZIP body identity differs")
        receipt["actual_zip"] = {"bytes": size, "sha256": h.hexdigest()}
        archive = a.output / "archive"
        archive.mkdir()
        seen, expanded = set(), 0
        with zipfile.ZipFile(zip_path) as z:
            for member in z.infolist():
                name = member.filename.rstrip("/") if member.is_dir() else member.filename
                relative = PurePosixPath(name)
                require(name and "\\" not in name and not relative.is_absolute()
                        and ".." not in relative.parts and str(relative) == name and name not in seen,
                        "noncanonical or duplicate ZIP member")
                seen.add(name)
                mode = member.external_attr >> 16
                require(not stat.S_ISLNK(mode) and (stat.S_IFMT(mode) in (0, stat.S_IFDIR, stat.S_IFREG)),
                        "nonregular ZIP member")
                require(not (member.flag_bits & 1), "encrypted ZIP member")
                destination = archive.joinpath(*relative.parts)
                if member.is_dir():
                    destination.mkdir(parents=True, exist_ok=True)
                    continue
                expanded += member.file_size
                require(0 <= member.file_size <= 128 * 1024 * 1024
                        and expanded <= 512 * 1024 * 1024, "expanded evidence exceeds budget")
                destination.parent.mkdir(parents=True, exist_ok=True)
                member_h, count = hashlib.sha256(), 0
                with z.open(member) as source, destination.open("xb") as target:
                    for chunk in iter(lambda: source.read(1024 * 1024), b""):
                        count += len(chunk)
                        require(count <= member.file_size, "ZIP member expanded length differs")
                        member_h.update(chunk)
                        target.write(chunk)
                require(count == member.file_size, "truncated ZIP member")
                destination.chmod(0o444)
                receipt["members"][name] = {"bytes": count, "sha256": member_h.hexdigest(),
                                           "zip_crc32": member.CRC, "crc_checked_to_eof": True}
        receipt.update(complete=True, expanded_bytes=expanded,
                       every_zip_member_body_read=True, storage_redirect_not_retained=True)
        save(a.output / "acquisition.json", receipt)
        print("READONLY_ARTIFACT_ACQUIRED " + json.dumps({
            "id": a.id, "zip": receipt["actual_zip"], "members": len(receipt["members"]),
            "expanded_bytes": expanded, "products_executed": 0}, sort_keys=True))
        if a.inspect:
            print("INSPECT_ROSTER " + json.dumps(receipt["members"], sort_keys=True))
            for name in sorted(receipt["members"]):
                path = archive / name
                if (name == "execution.json" or name.endswith("/execution.json") or name.endswith("/results.json")
                        or name.endswith("/checks.jsonl") or name.endswith("/runner.stderr.log")):
                    data = path.read_bytes()
                    limit = 200000 if name.endswith((".json", ".jsonl")) else 4000
                    selected = data if len(data) <= limit else data[-limit:]
                    print("INSPECT_BEGIN " + json.dumps({"path": name, "bytes": len(data),
                          "sha256": sha(data), "printed": len(selected), "tail_only": len(data) > limit}))
                    print(selected.decode("utf-8", errors="backslashreplace"))
                    print("INSPECT_END " + name)
    except BaseException as error:
        receipt["failure"] = {"type": type(error).__name__, "message": str(error)}
        save(a.output / "acquisition.json", receipt)
        raise

if __name__ == "__main__":
    main()
