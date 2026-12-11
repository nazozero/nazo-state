#!/usr/bin/env python3
"""Read-only TCP archive audit; no product execution, extraction or reconstruction.

The seven omitted empty native lock files are reported as an incomplete archive
inventory. Acceptance of the observed correctness scope is a separate field.
"""
import argparse
import collections
import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile


def digest(body):
    return {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}


def response(value):
    kind, data = value
    if kind == "$":
        return bytes.fromhex(data) if data is not None else None
    if kind == ":":
        return int(data)
    if kind == "*":
        return [response(item) for item in data] if data is not None else None
    return data if kind == "+" else {"kind": kind, "value": data}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--metadata", type=Path, required=True)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--study", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--job-log", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    errors = []

    def check(condition, name):
        if not condition:
            errors.append(name)

    def git(*parts):
        return subprocess.check_output(["git", "-C", str(args.repository), *parts],
            env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0"}, timeout=10)

    meta = json.loads(args.metadata.read_text())
    report = {"schema": "pr158-f-promotion-tcp-independent-audit-v1",
        "reviewed_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "auditor_sha256": digest(Path(__file__).read_bytes())["sha256"],
        "archive": {"artifact_id": meta["id"], "run_id": meta["run_id"],
                    "job_id": meta["job_id"], **digest(args.archive.read_bytes())}}
    check(report["archive"]["bytes"] == meta["size_in_bytes"]
          and "sha256:" + report["archive"]["sha256"] == meta["digest"], "original archive size/SHA")
    try:
        with zipfile.ZipFile(args.archive) as archive:
            names = set(archive.namelist())
            check(len(names) == len(archive.namelist()), "unique ZIP members")
            check(all(not name.startswith("/") and ".." not in Path(name).parts for name in names),
                  "safe archive member paths")
            bad_crc = archive.testzip()
            check(bad_crc is None, "archive CRC")
            report["archive"].update(members=len(names), crc_ok=bad_crc is None)

            def document(name):
                return json.loads(archive.read(name))

            inventory = document("observed/file-hashes.json")
            missing = {name: value for name, value in inventory.items() if "observed/" + name not in names}
            mismatches = [name for name, value in inventory.items()
                          if "observed/" + name in names and digest(archive.read("observed/" + name)) != value]
            expected_locks = {f"{scenario}/db{index}/.lock" for scenario, count
                              in [("routing_restart", 3), ("failover_rejoin", 4)] for index in range(count)}
            allowed_missing = set(missing) <= expected_locks and all(value == digest(b"") for value in missing.values())
            check(allowed_missing and not mismatches, "all stored inventory entries and omission identities")
            extra = sorted(names - {"observed/" + name for name in inventory}
                           - {"observed/file-hashes.json", "source.txt", "build.jsonl"})
            check(not extra, "no unaccounted ZIP members")
            report["inventory"] = {"declared": len(inventory), "verified_present": len(inventory) - len(missing),
                "complete": not missing and not mismatches, "missing_empty_native_locks": missing,
                "mismatches": mismatches, "unlisted": extra}
            job_log = args.job_log.read_text()
            check(not missing or "include-hidden-files: false" in job_log, "hidden upload exclusion documented")
            report["job_log"] = digest(args.job_log.read_bytes())

            receipt = document("observed/receipt.json")
            result = document("observed/result.json")
            check(receipt["passed"] is True and receipt["returncode"] == 0
                  and "failure" not in receipt and "cleanup_failure" not in receipt, "worker exit and cleanup")
            check(result["passed"] is True and result["candidate_nodes_only"] is True
                  and result["durability"] == "native Sync", "native candidate-only result")
            check(set(result["scenarios"]) == {"routing_restart", "failover_rejoin"}
                  and all(item["passed"] is True for item in result["scenarios"].values()), "both real TCP scenarios")
            check(not archive.read("observed/stderr.log").strip(), "no fixture stderr")
            source = archive.read("source.txt").decode().splitlines()
            tree = git("rev-parse", args.study + "^{tree}").decode().strip()
            check(source == receipt["source"] == [args.study, tree], "actual source commit/tree")
            check(meta["workflow_run"]["head_sha"] == args.study, "artifact study identity")
            production_delta = git("diff", "--name-only", args.candidate, args.study, "--",
                                   "Cargo.toml", "Cargo.lock", "src", "crates").decode().splitlines()
            check(not production_delta, "study production inputs equal frozen candidate")
            input_mismatches = [path for path, value in receipt["inputs_sha256"].items()
                                if digest(git("show", args.study + ":" + path))["sha256"] != value]
            check(not input_mismatches, "all nine frozen CLI/helper/build input hashes")
            report["source"] = {"study": args.study, "tree": tree, "candidate": args.candidate,
                "production_input_delta": production_delta, "verified_input_hashes": len(receipt["inputs_sha256"]),
                "input_mismatches": input_mismatches}

            build_bytes = archive.read("build.jsonl")
            check(digest(build_bytes)["sha256"] == receipt["cargo_messages_sha256"], "Cargo receipt SHA")
            events = [json.loads(line) for line in build_bytes.decode().splitlines() if line.strip()]
            actual = [event for event in events if event.get("reason") == "compiler-artifact"
                      and event.get("target", {}).get("name") == "nazo-state-server"
                      and event.get("executable") == receipt["server"]["path"]]
            check(actual == [receipt["artifact"]] and actual[0]["fresh"] is False, "actual fresh server build")
            check(any(event.get("reason") == "build-finished" and event.get("success") is True for event in events),
                  "actual build finished")
            artifact = receipt["artifact"]
            check(artifact["features"] == ["default", "probabilistic", "sentinel", "timeseries", "vector"]
                  and artifact["profile"]["test"] is False and artifact["profile"]["opt_level"] == "0"
                  and artifact["profile"]["debug_assertions"] is True
                  and artifact["target"]["kind"] == ["bin"], "actual default-feature debug binary profile")
            check(artifact["target"]["src_path"].endswith("/crates/nazo-state-server/src/main.rs"),
                  "actual server binary source")
            report["build"] = {"fresh": artifact["fresh"], "features": artifact["features"],
                "profile": artifact["profile"], "src_path": artifact["target"]["src_path"],
                "server_receipt": receipt["server"], "client_receipt": receipt["cli"],
                "cargo_messages_sha256": receipt["cargo_messages_sha256"]}

            wires = {}
            report["wire"] = {}
            for scenario in ["routing_restart", "failover_rejoin"]:
                rows = document("observed/" + scenario + "-wire.json")
                decoded = [(index, row["port"], [bytes.fromhex(value) for value in row["request_hex"]],
                            response(row["response"])) for index, row in enumerate(rows)]
                wires[scenario] = decoded
                commands = collections.Counter(" ".join(value.decode() for value in command[:2])
                    if command[0] == b"CLUSTER" else command[0].decode() for _, _, command, _ in decoded)
                report["wire"][scenario] = {"records": len(rows), "command_counts": dict(commands)}
            routing = wires["routing_restart"]
            ids = collections.defaultdict(list)
            for _, port, command, value in routing:
                if command[:2] == [b"CLUSTER", b"MYID"]:
                    ids[port].append(value)
            owners = {port for _, port, command, value in routing
                      if command == [b"SET", b"{cluster}:key", b"value"] and value == "OK"}
            check(len(owners) == 1, "one actual owner of the persisted routing key")
            owner = next(iter(owners))
            # The frozen fixture kills/restarts only the key's owner. The
            # other two Nazo nodes remain running as routing peers.
            check(len(ids) == 3 and len(ids[owner]) >= 2
                  and all(len(set(values)) == 1 for values in ids.values())
                  and len({values[0] for values in ids.values()}) == 3,
                  "restarted owner retains its identity among three actual nodes")
            report["wire"]["routing_restart"].update(topology_nodes=3, restarted_nodes=1,
                owner_identity_observations=len(ids[owner]), owner_identity_unchanged=len(set(ids[owner])) == 1)
            check(sum(command == [b"GET", b"{cluster}:key"] and value == b"value"
                      for _, _, command, value in routing) >= 3, "actual durable routing value reads including restart")
            error_values = [value["value"] for _, _, _, value in routing if isinstance(value, dict)
                            and value.get("kind") == "-"]
            check(any(value.startswith("MOVED ") for value in error_values)
                  and any(value.startswith("ASK ") for value in error_values)
                  and any(value.startswith("CROSSSLOT") for value in error_values), "actual routing error replies")

            failover = wires["failover_rejoin"]
            writes = [(index, port, command) for index, port, command, value in failover
                      if command[0] == b"SET" and value == "OK"]
            committed = next(row for row in writes if row[2][-1] == b"committed")
            promoted = next(row for row in writes if row[2][-1] == b"promoted")
            old_master, new_master, key = committed[1], promoted[1], committed[2][1]
            check(old_master != new_master and committed[0] < promoted[0], "writes move to another actual master")
            wait_index = next(index for index, port, command, value in failover
                              if port == old_master and command == [b"WAIT", b"1", b"500"] and value == 1)
            check(committed[0] < wait_index < promoted[0], "acknowledged committed write precedes promotion")
            role_rows = [(index, port, value) for index, port, command, value in failover
                         if command == [b"ROLE"] and isinstance(value, list)]
            check(any(wait_index < index < promoted[0] and port == new_master and value[0] == b"master"
                      for index, port, value in role_rows), "actual majority candidate becomes master")
            check(any(wait_index < index < promoted[0] and port == new_master
                      and command == [b"GET", key] and value == b"committed"
                      for index, port, command, value in failover), "actual promoted node retains committed value")
            manual_index = next(index for index, port, command, value in failover
                                if port == old_master and command == [b"CLUSTER", b"FAILOVER"] and value == "OK")
            check(any(promoted[0] < index < manual_index and port == old_master and value[0] == b"slave"
                      and value[2] == new_master for index, port, value in role_rows), "old master actually rejoins as replica")
            check(any(index > manual_index and port == old_master and value[0] == b"master"
                      for index, port, value in role_rows)
                  and any(index > manual_index and port == new_master and value[0] == b"slave" and value[2] == old_master
                          for index, port, value in role_rows), "actual coordinated reverse role transition")
            check(any(index > manual_index and port == old_master and command == [b"GET", key] and value == b"promoted"
                      for index, port, command, value in failover), "actual value retained after manual failover")
            report["wire"]["failover_rejoin"]["checked_order"] = ["SET committed", "WAIT 1", "new master",
                "GET committed", "SET promoted", "old master rejoins replica", "CLUSTER FAILOVER", "roles reverse", "GET promoted"]
            wal_names = sorted(name for name in names if name.endswith("/state.wal"))
            check(len(wal_names) == 7 and all(len(archive.read(name)) > 0 for name in wal_names), "seven retained native WAL files")
            report["native_wals"] = {name: digest(archive.read(name)) for name in wal_names}
            report["scenarios"] = result["scenarios"]
    except Exception as error:
        errors.append(type(error).__name__ + ": " + str(error))
    report["correctness_scope_passed"] = not errors
    report["errors"] = errors
    report["limits"] = [
        "Seven zero-byte db/.lock files are absent under the recorded include-hidden-files:false upload. Inventory completeness is false; no missing file was reconstructed.",
        "The server/client binaries are runner SHA receipts; their bytes are not included. Actual default-feature debug Cargo build and public-command observations are checked.",
        "Native Sync restart and ordinary failover observations do not establish power-loss, UPDATE-path incidence, forced deadline expiry over TCP, performance, or A-adapted acceptance.",
    ]
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"audit": str(args.output), "correctness_scope_passed": report["correctness_scope_passed"],
        "archive": report["archive"], "inventory": report.get("inventory"), "source": report.get("source"),
        "wire_records": {name: value["records"] for name, value in report.get("wire", {}).items()},
        "errors": errors}, indent=2))
    return 0 if report["correctness_scope_passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
