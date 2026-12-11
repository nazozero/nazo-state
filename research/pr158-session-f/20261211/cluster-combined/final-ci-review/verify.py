#!/usr/bin/env python3
"""Offline audit of F Cluster CI and its retained normal local TCP observations.

Reads immutable Git objects and retained files only. Does not run database or
compiler workloads. Individual checks are evidence checks, not test-case counts.
"""
from __future__ import annotations
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess
import zipfile

COMBINED = "cb6109a5ee68834ab87754a2102de13acf1c9089"
TRANSITION = "2817b710f6e3268f89d85f3bffcc59078226a451"
ZIP_SHA = "792c5a7ef437a8f32820656e89a4e6952c861b6d67e501581c47d4573cce00f7"
FEATURES = ["default", "probabilistic", "sentinel", "timeseries", "vector"]

def sha(data):
    return hashlib.sha256(data).hexdigest()

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--logs", type=Path, required=True)
    ap.add_argument("--zip", type=Path, required=True)
    ap.add_argument("--repo", type=Path, required=True)
    ap.add_argument("--output", type=Path, required=True)
    a = ap.parse_args()
    checks, failures, inputs = [], [], {}
    report = {"scope": __doc__, "refs": {"transition": TRANSITION, "combined": COMBINED}}

    def check(name, condition, detail=None):
        row = {"name": name, "passed": bool(condition)}
        if detail is not None:
            row["detail"] = detail
        checks.append(row)
        if not condition:
            failures.append(row)

    def read(path):
        data = path.read_bytes()
        inputs[path.name] = {"bytes": len(data), "sha256": sha(data)}
        return data

    def source(ref, path):
        return subprocess.check_output(["git", "-C", str(a.repo), "show", ref + ":" + path])

    def clean(data):
        text = re.sub(r"\x1b\[[0-9;]*m", "", data.decode())
        return re.sub(r"(?m)^\d{4}-\d\d-\d\dT[^ ]+ ", "", text)

    jobs_spec = [("48790971111", TRANSITION, {"correctness": 150003828994, "release-correctness": 150003828456}),
                 ("48793409926", COMBINED, {"correctness": 150012141224, "release-correctness": 150012141988}),
                 ("48793409973", COMBINED, {"local-native-sync-topology": 150012141516})]
    report["jobs"] = {}
    for run, ref, required in jobs_spec:
        data = json.loads(read(a.logs / ("jobs_" + run + ".json")))
        jobs = {j["name"]: j for j in data["jobs"]}
        report["jobs"][run] = [{k: j[k] for k in ("name", "id", "head_sha", "conclusion")} for j in jobs.values()]
        for name, ident in required.items():
            j = jobs.get(name, {})
            check(run + ":" + name, j.get("id") == ident and j.get("head_sha") == ref
                  and j.get("status") == "completed" and j.get("conclusion") == "success")
            check(run + ":" + name + ":steps", bool(j.get("steps"))
                  and all(s["conclusion"] == "success" for s in j.get("steps", [])))
        if run != "48793409973":
            for name in ("optimized-correctness", "native-service"):
                check(run + ":" + name + ":skipped", jobs.get(name, {}).get("conclusion") == "skipped")

    logs = {}
    for label, ref in [("transition-correctness", TRANSITION), ("transition-release", TRANSITION),
                       ("combined-correctness", COMBINED), ("combined-release", COMBINED), ("combined-tcp", COMBINED)]:
        text = clean(read(a.logs / (label + ".log")))
        logs[label] = text
        check(label + ":checkout", re.search(r"(?m)^" + ref + r"$", text) is not None)
        manifest = re.findall(r'\{\s*"passed": true,\s*"files": (\d+),\s*"failures": \[\]\s*\}', text)
        check(label + ":source-manifest", len(manifest) == 1)
        report.setdefault("source_manifest_files", {})[label] = list(map(int, manifest))

    report["unit_tests"] = {}
    for label, ref, modules, passed in [("transition", TRANSITION, ["demotion_tests"], 175),
                                       ("combined", COMBINED, ["demotion_tests", "update_tests"], 186)]:
        text = logs[label + "-correctness"]
        names = []
        for module in modules:
            path = "crates/nazo-state-server/src/cluster/bus/" + module + ".rs"
            s = source(ref, path).decode()
            found = re.findall(r"#\[test\]\s*fn (\w+)\(", s)
            check(label + ":" + module + ":eleven-source-tests", len(found) == 11)
            for name in found:
                exact = "test cluster::bus::" + module + "::" + name + " ... ok"
                check(label + ":ran:" + name, len(re.findall(r"(?m)^" + re.escape(exact) + r"$", text)) == 1)
                names.append("cluster::bus::" + module + "::" + name)
        check(label + ":server-lib-summary", f"test result: ok. {passed} passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;" in text)
        check(label + ":unoptimized-tests", "Finished `test` profile [unoptimized + debuginfo]" in text)
        check(label + ":all-feature-command", "cargo +1.100.0 test --workspace --all-features --locked" in text)
        check(label + ":strict-clippy", "cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings" in text)
        check(label + ":environment-ignore", "ignored, requires an io_uring-enabled Linux kernel" in text)
        report["unit_tests"][label] = {"new_named_tests": names, "server_lib_passed": passed, "server_lib_ignored": 1,
                                        "build": "unoptimized + debuginfo; not the skipped optimized job"}
        release = logs[label + "-release"]
        for marker in ("release-observe command-returncode=0 shell-status=0", "passed 27 Linux admission controls",
                       "Finished `release` profile [optimized + debuginfo]", "SERVICE_CGU: profile.release.package.nazo-state-server.codegen-units=128"):
            check(label + ":release:" + marker, marker in release)
        check(label + ":release-default-config-thin", 'lto = "thin"' in source(ref, "Cargo.toml").decode())
        check(label + ":native-fault-helpers-debug", "cargo +1.100.0 test --locked --features persistence --test write_contract --no-run" in release
              and "cargo +1.100.0 test --locked --features persistence --test owned_many_durable --no-run" in release
              and "Finished `test` profile [unoptimized + debuginfo]" in release)
        fault_cases = re.findall(r"(?m)^([a-z-]+) passed$", release)
        check(label + ":write-fault-cases", len(fault_cases) == 21, fault_cases)
        bounded = re.findall(r"(?m)^(put|delete) (enospc-header|enospc-partial|eio-postsync|kill-partial|kill-postsync|ack) \{", release)
        check(label + ":bounded-fault-cases", len(set(bounded)) == len(bounded) == 12)
        service = next(json.loads(line) for line in release.splitlines() if line.startswith('[{"mode": "memory", "passed":'))
        check(label + ":service-cases", len(service) == 5 and all(x["passed"] for x in service))
        check(label + ":directory-sync", '{"passed": true, "receipt": "target/directory-sync.json", "error": null}' in release)

    packed = read(a.zip)
    check("tcp:zip-identity", len(packed) == 307805 and sha(packed) == ZIP_SHA)
    with zipfile.ZipFile(a.zip) as z:
        names = z.namelist()
        check("tcp:zip-crc", z.testzip() is None)
        check("tcp:zip-members", len(names) == len(set(names)) == 36)
        receipt = json.loads(z.read("observed/receipt.json"))
        result = json.loads(z.read("observed/result.json"))
        tree = subprocess.check_output(["git", "-C", str(a.repo), "rev-parse", COMBINED + "^{tree}"], text=True).strip()
        check("tcp:source-tree", receipt["source"] == [COMBINED, tree] == z.read("source.txt").decode().splitlines())
        for path, expected in receipt["inputs_sha256"].items():
            check("tcp:input:" + path, sha(source(COMBINED, path)) == expected)
        check("tcp:build-json", sha(z.read("build.jsonl")) == receipt["cargo_messages_sha256"])
        events = [json.loads(line) for line in z.read("build.jsonl").decode().splitlines()]
        artifacts = [e for e in events if e.get("reason") == "compiler-artifact"
                     and e.get("target", {}).get("name") == "nazo-state-server"
                     and e.get("executable") == receipt["server"]["path"]]
        check("tcp:actual-artifact", artifacts == [receipt["artifact"]])
        profile = receipt["artifact"]["profile"]
        check("tcp:actual-features", receipt["artifact"]["features"] == FEATURES)
        check("tcp:actual-profile", profile == {"debug_assertions": True, "debuginfo": 2, "opt_level": "0", "overflow_checks": True, "test": False})
        check("tcp:build-success", any(e.get("reason") == "build-finished" and e.get("success") is True for e in events))
        check("tcp:worker-success", receipt["passed"] is True and receipt["returncode"] == 0 and result["passed"] is True
              and all(row["passed"] for row in result["scenarios"].values()))
        check("tcp:empty-worker-errors", z.read("observed/stderr.log") == b"")
        inventory = json.loads(z.read("observed/file-hashes.json"))
        absent = []
        for path, metadata in inventory.items():
            member = "observed/" + path
            if member not in names:
                absent.append(path)
                check("tcp:omitted-empty-lock:" + path, Path(path).name == ".lock" and metadata == {"bytes": 0, "sha256": sha(b"")})
                continue
            payload = z.read(member)
            check("tcp:payload:" + path, metadata == {"bytes": len(payload), "sha256": sha(payload)})
        check("tcp:inventory-covers-members", set(names) - {"build.jsonl", "source.txt", "observed/file-hashes.json"}
              == {"observed/" + p for p in inventory} - {"observed/" + p for p in absent})
        report["tcp_archive"] = {"members": len(names), "sha256": sha(packed), "omitted_manifest_empty_lock_files": absent,
                                 "server_elf_present": False, "server_identity_from_receipt_only": receipt["server"],
                                 "actual_features": receipt["artifact"]["features"], "actual_profile": profile}
        traces = {}
        for scenario, count in [("routing_restart", 74), ("failover_rejoin", 101)]:
            rows = json.loads(z.read("observed/" + scenario + "-wire.json"))
            check("tcp:" + scenario + ":observations", len(rows) == count)
            decoded = []
            for i, row in enumerate(rows):
                argv = [bytes.fromhex(x) for x in row["request_hex"]]
                check(f"tcp:{scenario}:{i}:shape", set(row) == {"port", "request_hex", "response"}
                      and bool(argv) and 0 < row["port"] <= 65535 and isinstance(row["response"], list))
                decoded.append((row["port"], argv, row["response"]))
            traces[scenario] = decoded
        r = traces["routing_restart"]
        moved = result["scenarios"]["routing_restart"]["result"]["moved"]
        owner, slot = moved[0]["owner"], moved[0]["slot"]
        check("tcp:routing:protocols", [x["protocol"] for x in moved] == [2, 3]
              and all(x["owner"] == owner and x["slot"] == slot for x in moved))
        find = lambda rows, argv: [(p, reply) for p, args, reply in rows if args == argv]
        sets = find(r, [b"SET", b"{cluster}:key", b"value"])
        check("tcp:routing:set-count", len(sets) == 6)
        for i, (port, reply) in enumerate(sets):
            expected = ["+", "OK"] if port == owner else ["-", f"MOVED {slot} 127.0.0.1:{owner}"]
            check("tcp:routing:set:" + str(i), reply == expected)
        ids = [reply for p, reply in find(r, [b"CLUSTER", b"MYID"]) if p == owner]
        check("tcp:routing:stable-id", len(ids) == 3 and ids[0] == ids[1] == ids[2])
        check("tcp:routing:reopen-value", r[-1] == (owner, [b"GET", b"{cluster}:key"], ["$", b"value".hex()]))
        for argv, response, count in [([b"SELECT", b"0"], ["+", "OK"], 2),
                                     ([b"SELECT", b"1"], ["-", "ERR SELECT is not allowed in cluster mode"], 2),
                                     ([b"SWAPDB", b"0", b"0"], ["-", "ERR SWAPDB is not allowed in cluster mode"], 2),
                                     ([b"SWAPDB", b"bad", b"bad"], ["-", "ERR SWAPDB is not allowed in cluster mode"], 2),
                                     ([b"MGET", b"{a}:a", b"{b}:b"], ["-", "CROSSSLOT Keys in request don't hash to the same slot"], 2)]:
            actual = find(r, argv)
            check("tcp:routing:" + repr(argv), len(actual) == count and all(x[1] == response for x in actual))
        dump = bytes.fromhex(find(r, [b"DUMP", b"{cluster}:key"])[0][1][1])
        for protocol in [2, 3]:
            key = f"{{cluster}}:restore-asking:{protocol}".encode()
            response = ["-", f"MOVED {slot} 127.0.0.1:{owner}"]
            check(f"tcp:restore:{protocol}:normal-routed", find(r, [b"RESTORE", key, b"0", dump])[0][1] == response)
            check(f"tcp:restore:{protocol}:alias", find(r, [b"RESTORE-ASKING", key, b"0", dump])[0][1] == ["+", "OK"])
            check(f"tcp:restore:{protocol}:busykey", find(r, [b"RESTORE-ASKING", key, b"bad", b"bad"])[0][1] == ["-", "BUSYKEY Target key name already exists."])
            check(f"tcp:restore:{protocol}:no-permission-leak", [x[1] for x in find(r, [b"GET", key])] == [response, ["$", b"value".hex()], response])
        f = traces["failover_rejoin"]
        index = lambda predicate: next(i for i, item in enumerate(f) if predicate(item))
        set_index = index(lambda x: x[1][0] == b"SET" and x[1][-1] == b"committed")
        master, argv, reply = f[set_index]
        key = argv[1]
        wait_index = index(lambda x: x[1][0] == b"WAIT")
        replica = next(p for p, args, _ in f if args[:2] == [b"CLUSTER", b"REPLICATE"])
        check("tcp:replication:same-port-write-wait", reply == ["+", "OK"] and wait_index > set_index and f[wait_index] == (master, [b"WAIT", b"1", b"500"], [":", "1"]))
        check("tcp:replication:replica-has-committed", (replica, ["$", b"committed".hex()]) in find(f, [b"GET", key]))
        role = lambda item, port, name: item[0] == port and item[1] == [b"ROLE"] and item[2][0] == "*" and item[2][1][0] == ["$", name.hex()]
        promoted = index(lambda x: role(x, replica, b"master"))
        follow_old = next(i for i, x in enumerate(f) if i > promoted and role(x, master, b"slave"))
        manual = index(lambda x: x[1] == [b"CLUSTER", b"FAILOVER"])
        final_master = next(i for i, x in enumerate(f) if i > manual and role(x, master, b"master"))
        final_replica = next(i for i, x in enumerate(f) if i > final_master and role(x, replica, b"slave"))
        check("tcp:roles:ordered-transitions", wait_index < promoted < follow_old < manual < final_master < final_replica)
        check("tcp:roles:rejoined-upstream", f[follow_old][2][1][2] == [":", str(replica)])
        check("tcp:roles:manual-upstream", f[final_replica][2][1][2] == [":", str(master)])
        check("tcp:manual:accepted", f[manual][0] == master and f[manual][2] == ["+", "OK"])
        check("tcp:rejoin:promoted-value", any(p == master and args == [b"GET", key] and reply == ["$", b"promoted".hex()] for p, args, reply in f[follow_old:manual]))
        check("tcp:manual:retained-value", f[-1] == (master, [b"GET", key], ["$", b"promoted".hex()]))
        check("tcp:all-candidate-sync", result["candidate_nodes_only"] is True and result["durability"] == "native Sync"
              and result["scenarios"]["routing_restart"]["result"]["reference_nodes"] == 0
              and result["scenarios"]["failover_rejoin"]["result"]["reference_voters"] == 0)
        check("tcp:native-wals", len([name for name in names if name.endswith("/state.wal")]) == 7)
        report["tcp_summary"] = {"recorded_request_reply_observations": {k: len(v) for k, v in traces.items()},
                                 "scenarios": result["scenarios"], "failover_seconds_one_observation": result["scenarios"]["failover_rejoin"]["result"]["failover_seconds"],
                                 "role_transition_trace_indexes": [set_index, wait_index, promoted, follow_old, manual, final_master, final_replica],
                                 "recording_limits": "Custom Connection.request only. Redis-py commands, raw async push reads, CLI output and replication/bus traffic are not retained as wire rows; their assertions and successful worker are separate evidence."}

    driver = source(COMBINED, "tools/redis_compat/cluster.py").decode()
    for marker in ('processes[i].kill()', 'processes[master_index].kill()', '"sync",', 'protocol in (2, 3)',
                   'assert pipe.execute() == [str(i).encode() for i in range(24)]', 'assert client.get(key) == b"manual"'):
        check("tcp:executed-driver:" + marker, marker in driver)
    report["limitations"] = ["22 new combined tests and TCP executable are debug/O0, not optimized libtest.",
        "Default release build succeeded with Cargo ThinLTO configuration and service CGU128 override; no retained verbose rustc/profile artifact is newly claimed here.",
        "Native write_contract/owned_many/directory helpers in the release job are debug test builds.",
        "TCP evidence has 175 recorded request/reply observations including repeated polling, not 175 independent tests.",
        "No captured PSYNC/FULLRESYNC exchange or bus UPDATE incidence. Replication/value/WAIT behavior observed through clients; exact synchronization mode is not established by these traces.",
        "ELF is not in this ZIP; its 800998184-byte runner-recorded hash is provenance, not an independent local ELF rehash.",
        "Seven zero-byte hidden .lock entries appear in the runner inventory but were omitted from the uploaded ZIP; none is fabricated locally.",
        "Normal process kills, local loopback, native Sync and selected restart/failover contracts do not prove physical power-loss, every publication interruption, or cross-machine behavior.",
        "The one 1.812-second promotion observation is not a latency distribution or performance claim.",
        "A's newer reduced-feature integration, automatic promotion admission coverage, and topology-predictor cost remain separate work."]
    report.update({"inputs": inputs, "checks": checks, "checks_total": len(checks), "failures": failures, "passed": not failures})
    a.output.parent.mkdir(parents=True, exist_ok=True)
    a.output.write_text(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"passed": not failures, "checks": len(checks), "failures": failures, "report": str(a.output)}, ensure_ascii=False))
    return int(bool(failures))

if __name__ == "__main__":
    raise SystemExit(main())
