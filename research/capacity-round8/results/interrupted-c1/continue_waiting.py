#!/usr/bin/env python3
"""One disclosed control continuation; never repeat an archived observation.

Usage: python3 -B audit/continue_waiting.py CAMPAIGN --build-receipt RECEIPT
Normally requires an exited runner with 181 successes and 161 jobs explicitly
not started because of interrupted_while_waiting_for_lock. A separate explicit
--termination-receipt permits the documented tool-termination recovery: the
original stays running/181, and only job 182 has an uncertain prior attempt.
Output is the NEW sibling CAMPAIGN-continuation; the original is never changed.
Both use blocking flock; tool recovery additionally discloses the uncertainty,
conservative budget reserve, and 342 valid observations versus 342-343 attempts.
"""
import argparse
import copy
import datetime
import fcntl
import gzip
import importlib.util
import json
import math
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True
SELF = Path(__file__).resolve()
RUNNER = SELF.parent.parent / "run.py"
PREFIX, TOTAL = 181, 342
WAIT_STOP = "interrupted_while_waiting_for_lock"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def argv_for(r, job, plan, frozen):
    kind = "census" if job["mode"] == "census" else "normal"
    binary = frozen["build_receipt"]["binaries"][kind]["path"]
    argv = ["taskset", "-c", str(plan["cpu"]), binary]
    argv += [str(job[k]) for k in
        ("scenario", "engine", "layout", "policy", "n", "shards", "ops", "mode", "seed", "denom")]
    return argv


def after_source(frozen):
    return {"git_head":frozen["git_head"], "git_tree":frozen["git_tree"],
        "inputs":frozen["inputs"], "dependencies":frozen["build_receipt"]["dependencies"],
        "binaries":{k:b["sha256"] for k,b in frozen["build_receipt"]["binaries"].items()},
        "verified_equal":True}


def check_tool_receipt(r, t, blobs, base, plan, jobs, frozen):
    require(t["schema"] == 1 and t["original_status"] == "running", "wrong termination receipt protocol")
    require(t["original_manifest_sha256"] == r.sha_bytes(blobs["manifest.json"]), "termination receipt binds another manifest")
    require(t["successful_archived_prefix"] == PREFIX and t["raw_gzip_members"] == 2*PREFIX
        and t["extra_or_suffix_raw_files"] == 0, "termination receipt prefix mismatch")
    require(t["all_raw_hashes_and_lengths_verified"] is True and t["current_frozen_inputs_and_elf_verified"] is True,
        "missing operator evidence checks")
    require(t["tool_termination_result"]["exit_code"] == 130, "unexpected tool termination")
    guard, process = t["guard_receipt"], t["post_termination_process_check"]
    require(guard["lock_path"] == plan["lock_path"] and guard["completed_prefix"] == PREFIX,
        "guard covered another lock/prefix")
    require(guard["acquired_unix"] < guard["released_unix"] <= process["checked_unix"] <= t["checked_unix"],
        "operator observation order is inconsistent")
    require(process["original_runner_absent"] is True and process["measurement_binaries_absent"] is True
        and process["method"], "missing session/actual-ELF observation gate")
    for kind, binary in frozen["build_receipt"]["binaries"].items():
        p = process["binaries"][kind]
        s = Path(binary["path"]).stat()
        require(p["path"] == binary["path"] and p["sha256_before"] == p["sha256_after"] == binary["sha256"],
            "operator checked another ELF")
        require(p["write_open_succeeded_without_any_write"] is True and p["bytes_and_identity_unchanged"] is True,
            "actual-ELF observation was not successful")
        require((s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns) == (p["device"],p["inode"],p["size"],p["mtime_ns"]),
            "actual ELF inode changed after the operator observation")
    known = t["last_waiting_telemetry"]
    require(known["source"] and all(math.isfinite(known[k]) and known[k] >= base[k]
        for k in ("active_seconds","queued_seconds","wall_seconds")), "invalid last-known telemetry")
    require(abs(known["wall_seconds"]-known["active_seconds"]-known["queued_seconds"]) < 1e-6,
        "last-known telemetry does not reconcile")
    reserve = max(0.0, t["checked_unix"]-guard["released_unix"])
    require(math.isfinite(reserve) and abs(reserve-t["unknown_activity_budget_reserve_seconds"]) < 1e-6,
        "unknown-activity reserve changed")
    require(known["active_seconds"]+reserve < plan["active_budget_seconds"], "conservative remaining budget exhausted")
    contract = t["archival_attempt_contract"]
    require(contract["retained_valid_observations_target"] == TOTAL
        and contract["physical_attempts_range"] == [TOTAL,TOTAL+1]
        and contract["completed_prefix_never_rerun"] == PREFIX
        and contract["uncertain_prior_unarchived_job"] == jobs[PREFIX]["id"], "attempt uncertainty contract differs")
    sensitivity = t["predeclared_sensitivity"]
    require(sensitivity["exclude_pair_from_sensitivity_only"] == [jobs[PREFIX-1]["id"],jobs[PREFIX]["id"]]
        and sensitivity["remaining_pairs"] == 4, "predeclared complete-pair sensitivity differs")


def inspect_original(r, original, receipt_path, termination):
    blobs = {name:(original/name).read_bytes() for name in ("manifest.json", "plan.json", "schedule.json")}
    manifest, plan, jobs = (json.loads(blobs[n]) for n in ("manifest.json", "plan.json", "schedule.json"))
    require(manifest["status"] != "complete", "original campaign already complete; nothing to continue")
    require("protocol_transition" not in manifest, "a continuation cannot itself be continued")
    require(manifest["planned"] == len(jobs) == TOTAL, "incomplete original schedule")
    if termination is None:
        require(manifest["status"] == "incomplete" and manifest.get("stop_reason") == WAIT_STOP
            and len(manifest["runs"]) == TOTAL, "no normal waiting-interruption finalization; explicit tool receipt required")
    else:
        require(manifest["status"] == "running" and len(manifest["runs"]) == PREFIX
            and "stop_reason" not in manifest and "source_after" not in manifest,
            "tool recovery only accepts the untouched running/181 original")
    require(plan == json.loads((r.HERE/"PLAN.json").read_text()), "original plan differs from frozen plan")
    require(jobs == r.jobs_for(plan), "original schedule differs from frozen order/seeds/arguments")
    frozen = r.freeze(receipt_path, r.HERE/"PLAN.json")
    require(frozen == manifest["source_before"], "original build/source/runtime identity differs")
    if termination is None:
        require(manifest.get("source_after") == after_source(frozen), "original final source verification missing or unequal")
    else:
        check_tool_receipt(r, termination, blobs, manifest, plan, jobs, frozen)
    for field in ("active_seconds", "queued_seconds", "wall_seconds"):
        require(isinstance(manifest[field], (int,float)) and math.isfinite(manifest[field]) and manifest[field] >= 0,
            "invalid original clock: " + field)
    require(abs(manifest["wall_seconds"]-manifest["active_seconds"]-manifest["queued_seconds"]) < 1e-6,
        "original active/queue/wall clocks do not reconcile")
    require(manifest["active_seconds"] < plan["active_budget_seconds"], "original active budget exhausted")
    raw = {}
    for index, record in enumerate(manifest["runs"]):
        job = jobs[index]
        require(record["job"] == job, "original record order/seed/arguments changed")
        if index >= PREFIX:
            require(record == {"job":job, "status":"not_started", "reason":WAIT_STOP},
                "suffix contains an attempted, failed, differently skipped or annotated job")
            continue
        require(record["status"] == "ok" and record.get("exit_code") == 0
            and record.get("termination", "missing") is None and "error" not in record,
            "prefix is not exactly 181 successful attempts")
        require(record["argv"] == argv_for(r, job, plan, frozen), "original child argv changed")
        for channel, suffix in (("stdout","stdout.jsonl"), ("stderr","stderr.txt")):
            meta = record[channel]
            relative = f"raw/{job['id']}.{suffix}.gz"
            require(meta["path"] == relative and relative not in raw, "unexpected or duplicate raw path")
            path = original/relative
            require(path.is_file() and not path.is_symlink(), "missing or nonregular original raw")
            packed = path.read_bytes()
            data = gzip.decompress(packed)
            require(len(packed) == meta["gzip_bytes"] and r.sha_bytes(packed) == meta["gzip_sha256"], "gzip hash/length mismatch")
            require(len(data) == meta["bytes"] and r.sha_bytes(data) == meta["sha256"], "raw hash/length mismatch")
            if channel == "stdout":
                r.validate_stream(data, job, plan)
            else:
                require(data == b"", "successful original attempt emitted stderr")
            raw[relative] = packed
    actual = {str(p.relative_to(original)) for p in (original/"raw").rglob("*") if p.is_file()}
    require(actual == set(raw) and len(raw) == 2*PREFIX, "extra, duplicate or missing original outputs")
    require(not any((original/n).exists() for n in ("raw.tar", "raw.tar.gz")), "ambiguous additional raw archive")
    return manifest, plan, jobs, frozen, blobs, raw


def main():
    require(__debug__, "do not disable the frozen runner's validation assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    parser.add_argument("--build-receipt", type=Path, required=True)
    parser.add_argument("--termination-receipt", type=Path)
    args = parser.parse_args()
    spec = importlib.util.spec_from_file_location("q8_frozen_runner", RUNNER)
    r = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(r)
    original, receipt_path = args.campaign.resolve(), args.build_receipt.resolve()
    termination_path = args.termination_receipt.resolve() if args.termination_receipt else None
    termination_bytes = termination_path.read_bytes() if termination_path else None
    termination = json.loads(termination_bytes) if termination_bytes is not None else None
    base, plan, jobs, frozen, blobs, raw = inspect_original(r, original, receipt_path, termination)
    known = termination["last_waiting_telemetry"] if termination else base
    reserve = termination["unknown_activity_budget_reserve_seconds"] if termination else 0.0
    budget_prior = known["active_seconds"]+reserve
    controller_bytes = SELF.read_bytes()
    controller_sha = r.sha_bytes(controller_bytes)
    original_hashes = {name:r.sha_bytes(data) for name,data in blobs.items()}
    out = original.with_name(original.name + "-continuation")
    out.mkdir(exist_ok=False)
    (out/"raw").mkdir()
    (out/"original-manifest.json").write_bytes(blobs["manifest.json"])
    for name in ("plan.json", "schedule.json"):
        (out/name).write_bytes(blobs[name])
    (out/"continue_waiting.py").write_bytes(controller_bytes)
    (out/"build-receipt.json").write_bytes(receipt_path.read_bytes())
    if termination_bytes is not None:
        (out/"tool-termination-receipt.json").write_bytes(termination_bytes)
    # Evidence copies preserve canonical paths for the unchanged independent
    # verifier. These 362 files are not additional attempts or recompression.
    for relative, packed in raw.items():
        (out/relative).write_bytes(packed)
    continued_host = r.host_snapshot()
    new_start = datetime.datetime.fromisoformat(continued_host["utc"])
    old_anchor = (datetime.datetime.fromtimestamp(termination["checked_unix"], datetime.timezone.utc)
        if termination else datetime.datetime.fromisoformat(base["host_after"]["utc"]))
    gap = (new_start-old_anchor).total_seconds()
    utc_before = (new_start-datetime.datetime.fromisoformat(base["host_before"]["utc"])).total_seconds()
    transition = {"schema":1, "kind":"explicit_tool_termination_recovery" if termination else "explicit_control_protocol_continuation",
        "original_campaign":str(original), "original_status":base["status"], "original_stop_reason":base.get("stop_reason"),
        "original_manifest_copy":"original-manifest.json", "original_file_sha256":original_hashes,
        "controller":{"path":str(SELF), "copy":"continue_waiting.py", "sha256":controller_sha},
        "frozen_runner_sha256":r.sha(RUNNER), "build_receipt_sha256":r.sha(receipt_path),
        "prefix_preserved":PREFIX, "remaining_observations_to_collect":TOTAL-PREFIX,
        "remaining_proven_never_started":TOTAL-PREFIX-(1 if termination else 0),
        "old_lock_protocol":"per-job LOCK_EX|LOCK_NB with one-second polling",
        "new_lock_protocol":"per-job blocking LOCK_EX on the identical lock file",
        "reason":"cooperating lock queue starvation; no benchmark result selection",
        "active_budget_seconds":plan["active_budget_seconds"], "known_active_seconds_already_used":known["active_seconds"],
        "unknown_activity_budget_reserve_seconds":reserve,
        "remaining_active_seconds_at_handoff":plan["active_budget_seconds"]-budget_prior,
        "original_timing":{k:base[k] for k in ("wall_seconds","queued_seconds","active_seconds")},
        "last_known_timing":{k:known[k] for k in ("wall_seconds","queued_seconds","active_seconds")},
        "handoff_gap_utc_seconds":gap, "continuation_host_before":continued_host,
        "handoff_gap_anchor":"operator post-tool observation, not original finish" if termination else "original final host observation",
        "raw_copy_contract":"prefix gzip bytes copied unchanged; no prefix process is rerun",
        "wall_contract":"wall/queue/active counters sum only known original intervals and measured continuation intervals; UTC total is separately estimated",
        "no_archived_observation_repeated":True, "original_manifest_not_relabelled":True}
    if termination:
        transition.update(tool_termination_receipt={"path":str(termination_path), "copy":"tool-termination-receipt.json",
            "sha256":r.sha_bytes(termination_bytes)}, original_final_source_receipt_available=False,
            source_validation="post-tool startup and continuation-final verification; no original source_after is invented",
            operator_observation_scope="closed tool session plus unchanged actual-ELF-inode write-open observations; not global ps or a proof about every mapping/LSM exception",
            uncertain_prior_unarchived_attempt={"job":jobs[PREFIX], "status":"prior unarchived attempt cannot be excluded"},
            unknown_prior_queued_tail_seconds=None, unknown_prior_active_seconds=None,
            reserve_contract="conservative budget deduction, including idle/review; not observed runtime and not an estimate that unknown activity is zero",
            archival_attempt_contract=termination["archival_attempt_contract"],
            predeclared_sensitivity=termination["predeclared_sensitivity"])
    r.write_json(out/"continuation-receipt.json", transition)
    transition_sha = r.sha(out/"continuation-receipt.json")
    manifest = {"schema":1, "manifest_kind":"composite_original_plus_explicit_continuation",
        "status":"running", "source_before":frozen, "host_before":base["host_before"],
        "planned":TOTAL, "protocol_transition":transition, "protocol_transition_sha256":transition_sha,
        "runs":copy.deepcopy(base["runs"])}
    if termination:
        manifest.update(strict_original_campaign_complete=False,
            completion_scope="342 valid archived observations under a disclosed recovery protocol; original attempt completeness is not claimed")
        manifest["runs"].extend({"job":job, "status":"not_started"} for job in jobs[PREFIX:])
    for index, record in enumerate(manifest["runs"]):
        record["controller"] = "original" if index < PREFIX else "continuation"
        record["attempt_class"] = ("archived_original" if index < PREFIX else
            "recovery_after_possible_unarchived_attempt" if termination and index == PREFIX else "first_attempt")
        if index >= PREFIX:
            record["reason"] = "pending_continuation"
    began, queued = time.monotonic(), 0.0

    def timing():
        wall = time.monotonic()-began
        return {"wall_seconds":known["wall_seconds"]+wall,
            "queued_seconds":known["queued_seconds"]+queued,
            "active_seconds":known["active_seconds"]+wall-queued,
            "budget_accounted_active_seconds":budget_prior+wall-queued,
            "unknown_activity_budget_reserve_seconds":reserve,
            "continuation_wall_seconds":wall, "continuation_queued_seconds":queued,
            "handoff_gap_utc_seconds":gap, "end_to_end_wall_seconds_estimate":utc_before+wall}

    def check():
        r.check_identity(frozen, receipt_path)
        require(r.sha(SELF) == r.sha(out/"continue_waiting.py") == controller_sha, "continuation controller changed")
        require(r.sha(out/"continuation-receipt.json") == transition_sha, "protocol receipt changed")
        for name, expected in original_hashes.items():
            require(r.sha(original/name) == expected, "original evidence changed: " + name)
            copied = "original-manifest.json" if name == "manifest.json" else name
            require(r.sha(out/copied) == expected, "evidence copy changed: " + name)
        if termination:
            expected = transition["tool_termination_receipt"]["sha256"]
            require(r.sha(termination_path) == r.sha(out/"tool-termination-receipt.json") == expected,
                "tool termination receipt changed")
            check_tool_receipt(r, termination, blobs, base, plan, jobs, frozen)

    stop = None
    r.write_json(out/"manifest.json", manifest)
    with open(plan["lock_path"], "a") as lock:
        for index in range(PREFIX, TOTAL):
            job = jobs[index]
            if timing()["budget_accounted_active_seconds"] >= plan["active_budget_seconds"]:
                stop = "active_campaign_budget_exhausted"
                break
            wait_began = time.monotonic()
            print(json.dumps({"status":"blocking_wait_for_lock", "next_job":job["id"], **timing()}), flush=True)
            acquired = False
            try:
                fcntl.flock(lock, fcntl.LOCK_EX)
                acquired = True
            except KeyboardInterrupt:
                stop = WAIT_STOP
            finally:
                queued += time.monotonic()-wait_began
            if not acquired:
                break
            record = {"job":job, "controller":"continuation", "status":"not_started",
                "attempt_class":manifest["runs"][index]["attempt_class"]}
            stdout = stderr = b""
            attempted = False
            try:
                check()
                deadline = began + plan["active_budget_seconds"]-budget_prior+queued
                if time.monotonic() >= deadline:
                    stop = "active_campaign_budget_exhausted"
                    record["reason"] = stop
                    break
                expected_argv = argv_for(r, job, plan, frozen)
                for suffix in ("stdout.jsonl", "stderr.txt"):
                    require(not (out/"raw"/f"{job['id']}.{suffix}.gz").exists(), "refuse to repeat an output-bearing job")
                attempted = True
                record.update(status="running", argv=expected_argv)
                manifest["runs"][index] = record
                r.write_json(out/"manifest.json", manifest)
                details, stdout, stderr = r.execute(job, expected_argv[3], plan, deadline)
                record.update(details)
                record["stdout"] = r.raw_file(out, job["id"], "stdout.jsonl", stdout)
                record["stderr"] = r.raw_file(out, job["id"], "stderr.txt", stderr)
                record["status"] = "failed"
                require(details["argv"] == expected_argv, "execution argv differed")
                if details["exit_code"] == 0 and details["termination"] is None:
                    r.validate_stream(stdout, job, plan)
                    record["status"] = "ok"
                if details["termination"] == "interrupted":
                    stop = "interrupted"
                check()
            except (Exception, KeyboardInterrupt) as error:
                record.update(status="failed" if attempted else "not_started", error=f"{type(error).__name__}: {error}")
                if attempted:
                    for channel, suffix, data in (("stdout","stdout.jsonl",stdout), ("stderr","stderr.txt",stderr)):
                        if channel not in record:
                            require(not (out/"raw"/f"{job['id']}.{suffix}.gz").exists(), "partial raw exists; preserve without overwriting")
                            record[channel] = r.raw_file(out, job["id"], suffix, data)
                if isinstance(error, KeyboardInterrupt) or not attempted:
                    stop = "controller_interrupted_or_preflight_failed"
                try:
                    check()
                except Exception as identity_error:
                    stop = f"identity_changed: {identity_error}"
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
                manifest["runs"][index] = record
            manifest.update(timing())
            r.write_json(out/"manifest.json", manifest)
            if (index+1) % 10 == 0 or index+1 == TOTAL:
                print(json.dumps({"completed_attempts":index+1, "planned":TOTAL, **timing()}), flush=True)
            if stop:
                break
    for record in manifest["runs"][PREFIX:]:
        if record["status"] == "not_started":
            record["reason"] = stop or "not_executed"
    try:
        check()
        require(r.freeze(receipt_path, r.HERE/"PLAN.json") == frozen, "final full source/dependency/ELF identity differs")
        for relative, packed in raw.items():
            require((original/relative).read_bytes() == (out/relative).read_bytes() == packed, "original raw/copy changed")
        manifest["source_after"] = after_source(frozen)
    except Exception as error:
        stop = stop or f"final_identity_failed: {error}"
        manifest["source_after"] = {"verified_equal":False, "error":str(error)}
    manifest.update(status="complete" if not stop and all(x["status"]=="ok" for x in manifest["runs"]) else "incomplete",
        stop_reason=stop, host_after=r.host_snapshot(), **timing())
    if termination:
        manifest["source_after_origin"] = "continuation-final observation; original source_after remains absent"
        manifest["archived_valid_observations"] = sum(x["status"] == "ok" for x in manifest["runs"])
        manifest["possible_unarchived_attempt_count"] = 1
    r.write_json(out/"manifest.json", manifest)
    r.summarize(out)
    print(json.dumps({"continuation":str(out), "original_status_unchanged":base["status"], "status":manifest["status"]}), flush=True)
    return 0 if manifest["status"] == "complete" else 1


if __name__ == "__main__":
    raise SystemExit(main())
