#!/usr/bin/env python3
"""Independent original Hot24 input-failure audit from retained stream bytes.

This scope cannot accept builds, executable bodies, observations, or performance.
The exact failed run is retained separately from the later source-ref correction.
"""
import argparse
import datetime as dt
import importlib.util
import json
import os
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from hot_evidence_v1 import CachedStreamEvidence, decode_json, file_identity, need, sha
BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
HEAD = "62842f7929a201ac77bd74ade664c5cb31ee885a"
TREE = "e221e60091c4110444f5254a0b6c9a160ddd343e"
PREPARED = "5950aba8d9a92b95bd8e4cbab60d0c9dcca761e5"
MEASUREMENT = "29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e"
MISSING_REF = "713a2bccf162bc90810b81d910f7ec45e80174b0"
PREFIX = "research/pr158-session-g/ts-bind-hot-study-20261211/"
RUN = 48851457700
JOB = 150217718822
ARTIFACT = 16559725229
ARCHIVE = dict(bytes=220863, sha256="02d99b917dac813a767f9b2188867ae35e45ce847ceb89341d74421af41da934")
STREAM_SHA = "4469c6abbd17eef699848a4f602e29e885ab49e2a79439cbaea013d849b16121"
API_SHA = "ea2a44d2324cb51594e783637b09b9d0005e7d32c2489b5f0b62892d7e32db52"
DOWNLOAD_SHA = "7d9f0d41c00fb8f747b826b7311fc5a25d77edee22cb6ae62c2d432e3639f79d"
OBJECTS_SHA = "3a818cdfabb3a9f20a8cc104f6406e03434b1079997a5666535cddefbd6ea69d"
DECLARED = ["build-baseline", "build-candidate", "untimed"] + [f"cells/{i:02d}/{p}" for i in range(24) for p in ("aa", "ab")]
FETCH = "fetch/" + MISSING_REF
MEMBERS = {
    "authorization.json", "cpu-topology.json", "cpuinfo.txt", "failure.log", "inventory.json",
    "measurement-contract.json", "meminfo.before.txt", "result.json", "study-source.json",
    *(FETCH + "/" + name for name in ("command.json", "completion.json", "stdout.log", "stderr.log")),
}


def checked_file(path, expected):
    raw = Path(path).read_bytes()
    need(sha(raw) == expected, "frozen independent input receipt: " + str(path))
    return decode_json(raw)


def prefix_shape(e):
    """Reject every attempt to turn a post-input/partial measurement into this scope."""
    c = e.check
    c(set(e.names) == MEMBERS and len(e.names) == 13, "exact complete input-failure member set")
    value = e.json("result.json")
    c(value["schema"] == "pr158.g.ts-bind.hot24.v1", "original result schema")
    c(value["study_sha"] == HEAD and value["study_tree"] == TREE, "original published study identity")
    c(value["baseline"] == BASE and value["candidate"] == CANDIDATE
      and value["measurement_sha256"] == MEASUREMENT, "unchanged exact product pair and measurement")
    c(value["complete"] is False and value["adopt"] is False
      and value["status"] == "failed_prefix_preserved", "failed original terminal state retained")
    c(value["stages"] == [] and value["skipped"] == [] and value["uncompleted"] == DECLARED,
      "all 51 downstream stages explicitly unexecuted")
    c("timing_started_at" not in value, "no timing was entered")
    start = dt.datetime.fromisoformat(value["started_at"])
    end = dt.datetime.fromisoformat(value["finished_at"])
    c(start.tzinfo is not None and end.tzinfo is not None and end >= start, "original failure UTC interval")
    lock = value["lock"]
    c(lock["mode"] == "exclusive-nonblocking" and lock["physical_host_exclusive"] is False
      and isinstance(lock["path"], str) and lock["path"].startswith("/")
      and type(lock["device"]) is int and type(lock["inode"]) is int, "logical lock receipt, no host-exclusivity claim")
    command = e.json(FETCH + "/command.json")
    completion = e.json(FETCH + "/completion.json")
    for key, item in command.items():
        c(completion.get(key) == item, "unchanged original launch field: " + key)
    c(command["argv"] == ["git", "fetch", "--no-tags", "origin", MISSING_REF], "exact failed native Git fetch")
    c(command["own_process_group"] is True and command["inherited_process_group"] is None,
      "outer fetch owns its process group")
    c(command["affinity_cpus"] is None and command["environment"] == {}, "no build/profile environment entered")
    c(type(command["pid"]) is int and command["pid"] > 0
      and type(command["started_ns"]) is int
      and type(completion["ended_ns"]) is int and completion["ended_ns"] > command["started_ns"],
      "actual completed fetch process and original monotonic interval")
    c(command["timeout_seconds"] == 180 and completion["exit_code"] == 128
      and completion.get("timed_out", False) is False, "actual non-timeout native fetch failure")
    c(start <= dt.datetime.fromisoformat(command["started_at"])
      <= dt.datetime.fromisoformat(completion["ended_at"]) <= end, "fetch lies inside original run interval")
    stderr = e.read(FETCH + "/stderr.log")
    c(stderr == ("fatal: remote error: upload-pack: not our ref " + MISSING_REF + "\n").encode(),
      "original precise unavailable-ref diagnostic")
    c(e.read(FETCH + "/stdout.log") == b"", "no omitted fetch stdout")
    failure = e.read("failure.log").decode()
    c("AssertionError: command failed:" in failure and FETCH in failure
      and "command failed:" in value["error"] and FETCH in value["error"], "same failure retained in traceback/result")
    starts = {p[:-len("/command.json")] for p in e.names if p.endswith("/command.json")}
    finishes = {p[:-len("/completion.json")] for p in e.names if p.endswith("/completion.json")}
    c(starts == finishes == {FETCH}, "union of all process starts/completions is exactly one failed fetch")
    return value, command, completion


def audit(args, report):
    api = checked_file(args.original / "original-artifact-api-metadata.json", API_SHA)
    download = checked_file(args.original / "original-download-receipt.json", DOWNLOAD_SHA)
    need(len(api["artifacts"]) == 1, "one original API artifact")
    item = api["artifacts"][0]
    need(item["id"] == ARTIFACT and item["size_in_bytes"] == ARCHIVE["bytes"]
         and item["digest"] == "sha256:" + ARCHIVE["sha256"]
         and item["workflow_run"]["id"] == RUN and item["workflow_run"]["head_sha"] == HEAD,
         "exact API-bound original run and archive identity")
    need(download["run"] == RUN and download["job"] == JOB and download["head_sha"] == HEAD
         and download["artifact_id"] == ARTIFACT
         and {k: download[k] for k in ARCHIVE} == ARCHIVE, "original unique download identity")
    e = CachedStreamEvidence(args.original / "original-text-cache",
                             args.original / "original-member-stream-proof.json", STREAM_SHA)
    report["evidence_scope"] = e.scope
    report["original_artifact"] = dict(id=ARTIFACT, run=RUN, job=JOB, **ARCHIVE)
    need(e.stream_proof["artifact_id"] == ARTIFACT
         and e.stream_proof["archive_sha256"] == ARCHIVE["sha256"]
         and e.stream_proof["actual_elf_bodies"] == 0, "original one-stream proof is bound to failed run")
    value, launch, completion = prefix_shape(e)
    report["failure"] = dict(stage=FETCH, exit_code=completion["exit_code"],
                             diagnostic=e.read(FETCH + "/stderr.log").decode().strip(),
                             command=launch, original_error=value["error"])
    report["uncompleted"] = list(value["uncompleted"])
    # Retain these small semantic inputs before verifying all remaining members.
    # A hash-only body is deliberately never decompressed a second time.
    source = e.json("study-source.json")
    cfg = e.json("measurement-contract.json")
    auth = e.json("authorization.json")
    report["inventory"] = e.inventory()
    report["cache_checks"] = e.checks

    helper = args.objects_helper.read_bytes()
    need(sha(helper) == OBJECTS_SHA, "frozen independently reviewed native Objects implementation")
    spec = importlib.util.spec_from_file_location("hot_native_objects", args.objects_helper)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    counts = {"source": 0}
    def check(value, text):
        counts["source"] += 1
        need(value, text)
    module.check = check
    objects = module.Objects(args.repo, cached={"path": str(args.source_cache), "sha256": args.source_cache_sha256})
    objects.prepare_digests((HEAD,))
    source_map = objects.receipt(source, HEAD)
    check(source["ignored_files"] == [], "original study has no undeclared ignored inputs")
    check(source["path"] == launch["cwd"] and source["path"].startswith("/"), "failed fetch executed in exact original study source")
    check(objects.git("rev-parse", HEAD + "^").decode().strip() == PREPARED, "original active commit directly follows frozen prepared study")
    check(cfg == decode_json(objects.blob(HEAD, PREFIX + "contract.json")), "normalized original contract equals actual Git source")
    canonical = json.dumps(cfg["measurement"], sort_keys=True, separators=(",", ":")).encode()
    check(sha(canonical) == cfg["measurement_sha256"] == MEASUREMENT, "unchanged frozen measurement body")
    check(auth == decode_json(objects.blob(HEAD, PREFIX + "authorization.json")), "original authorization exactly equals actual source")
    check(auth["execution_enabled"] is True and auth["baseline"] == BASE and auth["candidate"] == CANDIDATE
          and auth["measurement_sha256"] == MEASUREMENT and auth["prepared_commit"] == PREPARED,
          "correct original authorized pair and preparation")
    check(len(auth["runtime_sources"]) == 12 and len(auth["independent_reviews"]) == 2
          and len({x["reviewer"] for x in auth["independent_reviews"]}) == 2,
          "original 12 source bindings and two distinct review authors")
    for path, expected in auth["runtime_sources"].items():
        check(source_map[path]["sha256"] == expected, "actual original reviewed runtime source: " + path)
    for row in auth["independent_reviews"]:
        body = objects.blob(HEAD, row["path"])
        review = decode_json(body)
        check(sha(body) == row["sha256"] and review["blocking_findings"] == []
              and review["runtime_sources"] == auth["runtime_sources"], "original exact-source review receipt")
    check(sum(row.get("commit") == MISSING_REF for row in cfg["inheritance"].values()) == 4,
          "original four unreachable helper references retained")
    report["source"] = dict(full_original_source_SHA256_verified=True, sha=HEAD, tree=TREE,
                            files=len(source_map), old_cached_blobs=objects.cached_entries,
                            newly_hashed_blobs=objects.new_entries, source_checks=counts["source"],
                            manifest_check_actually_executed=False,
                            source_preflight_actually_executed=False)
    cache = dict(schema="pr158.session-g.native-git-blob-digests.v1", entries=objects.digests)
    with args.cache_output.open("x") as stream:
        stream.write(json.dumps(cache, sort_keys=True, separators=(",", ":")) + "\n")
    report["new_source_cache"] = dict(path=str(args.cache_output), **file_identity(args.cache_output))
    report.update(audit_verified=True, checks=e.checks + counts["source"],
                  original_run_complete=False, complete_hot_facet=False, adopt=False,
                  observed_build_processes=0, actual_ELF_bodies=0,
                  observed_AA_processes=0, observed_AB_processes=0,
                  metric_acceptance="unknown: input fetch failed before builds or observations",
                  corrected_publication_is_separate=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--original", type=Path, required=True)
    p.add_argument("--repo", type=Path, required=True)
    p.add_argument("--objects-helper", type=Path, required=True)
    p.add_argument("--source-cache", type=Path, required=True)
    p.add_argument("--source-cache-sha256", required=True)
    p.add_argument("--cache-output", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    need(not args.output.exists() and not args.cache_output.exists(), "new report/cache paths required before original evidence is read")
    need(args.output.resolve() != args.cache_output.resolve(), "distinct new output/cache paths")
    report = dict(schema="session-g.ts-hot.failed-input-audit.v1", audit_verified=False,
                  original_run=RUN, original_head=HEAD, future_fixed_run_not_audited=True,
                  created_at=dt.datetime.now(dt.timezone.utc).isoformat(),
                  implementation=file_identity(Path(__file__)),
                  original_directory=str(args.original.resolve()), source_repo=str(args.repo.resolve()),
                  source_cache=dict(path=str(args.source_cache), sha256=args.source_cache_sha256),
                  errors=[])
    try:
        audit(args, report)
    except Exception as error:
        report["errors"].append(repr(error))
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x") as stream:
            stream.write(json.dumps(report, sort_keys=True, indent=2, allow_nan=False) + "\n")
    print(json.dumps({k: report.get(k) for k in ("audit_verified", "checks", "errors", "complete_hot_facet", "observed_build_processes", "actual_ELF_bodies", "observed_AA_processes", "observed_AB_processes")}))
    return 0 if report["audit_verified"] else 1


if __name__ == "__main__":
    sys.exit(main())
