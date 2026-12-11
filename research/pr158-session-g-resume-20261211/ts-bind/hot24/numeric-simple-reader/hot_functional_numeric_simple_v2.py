"""Independent original functional, wire, process and persistence evidence.

Numerical throughput/histogram/PID-delta calculations live in hot_metrics_v1.
This module proves their actual source/ELF/function prerequisites; producer
validity flags alone never satisfy a gate. Every original failure stays unknown.
"""
import datetime as dt
from pathlib import PurePosixPath

from hot_evidence_v1 import need, sha
from hot_resp_numeric_simple_v2 import (CASES, COHORTS, frames, kv_checksum, native17_checksum,
                         one, point_rows, public_query, recorded, sample_bytes, sample_range,
                         successful, wire, words)


class Functional:
    def __init__(self, evidence, source, contract):
        self.e = evidence
        self.source = source
        self.contract = contract
        self.m = contract["measurement"]
        self.out = PurePosixPath(source["output_root"])
        self.affinity = source["run_config"]["affinity"]
        self.aliases = source["aliases"]
        self.checks = 0
        self.processes = {}
        self.references = {}
        self.errors = []
        self.oracle = None
        self.observed = []
        self.capture_periods = {}

    def check(self, value, text):
        self.checks += 1
        need(value, text)

    def utc(self, value):
        self.check(isinstance(value, str), "original aware UTC timestamp field")
        try:
            parsed = dt.datetime.fromisoformat(value)
        except ValueError:
            self.check(False, "original aware UTC timestamp field")
        self.check(parsed.tzinfo is not None and parsed.utcoffset() is not None,
                   "original aware UTC timestamp field")
        return parsed

    def process_interval(self, value):
        start, end = self.utc(value["started_at"]), self.utc(value["ended_at"])
        self.check(start <= end, "original process UTC interval")
        return start, end

    def record_capture(self, stem, receipt):
        start, end = self.utc(receipt["started_at"]), self.utc(receipt["finished_at"])
        self.check(start <= end and stem not in self.capture_periods,
                   "unique ordered original capture UTC interval")
        self.capture_periods[stem] = {k: receipt[k] for k in ("started_at", "finished_at")}

    def capture_lifetime(self, folder, server_done):
        selected = {key: value for key, value in self.capture_periods.items()
                    if key == folder or key.startswith(folder + "/")}
        self.check(bool(selected), "capture group has original helper/exchange periods")
        start, end = self.process_interval(server_done)
        for value in selected.values():
            self.check(start <= self.utc(value["started_at"]) <= self.utc(value["finished_at"]) <= end,
                       "capture UTC interval is within associated original service lifetime")
        return dict(capture_records=len(selected), service_pid=server_done["pid"],
                    scope="actual capture times and source-associated service lifetime; no invented per-request /proc sample")

    def persistence_order(self, initial, before, reopened, after, *, replay=None):
        self.check(bool(initial) and bool(before) and bool(after) and (bool(reopened) or replay is not None),
                   "persistent restart has actual initial, WAL and reopened process evidence")
        initial_end = max(self.process_interval(x)[1] for x in initial)
        before_times = [self.utc(x["observed_at"]) for x in before]
        self.check(all(value >= initial_end for value in before_times),
                   "before-WAL UTC observations follow all initial process exits")
        restart_intervals = [self.process_interval(x) for x in reopened]
        replay_interval = None if replay is None else self.process_interval(replay)
        starts = [x[0] for x in restart_intervals] + ([] if replay_interval is None else [replay_interval[0]])
        self.check(all(value <= min(starts) for value in before_times),
                   "before-WAL UTC observations precede every actual reopen process")
        self.check(all(start >= initial_end for start in starts),
                   "every reopened process starts after all initial processes have exited")
        if replay_interval is not None and restart_intervals:
            self.check(all(start <= replay_interval[0] <= replay_interval[1] <= end for start,end in restart_intervals),
                       "actual replay UTC lifetime is within reopened service lifetime")
        final_end = max([x[1] for x in restart_intervals] + ([] if replay_interval is None else [replay_interval[1]]))
        self.check(all(self.utc(x["observed_at"]) >= final_end for x in after),
                   "after-WAL UTC observations follow all reopened process exits")
        return dict(initial_exit_utc=initial_end.isoformat(), first_reopen_utc=min(starts).isoformat(),
                    final_exit_utc=final_end.isoformat(), scope="original UTC only; no monotonic conversion")

    def member(self, value):
        p = PurePosixPath(value)
        self.check(p.is_absolute() and ".." not in p.parts and p.is_relative_to(self.out),
                   "actual evidence path is inside original output root")
        return p.relative_to(self.out).as_posix()

    def absolute(self, relative):
        return str(self.out / relative)

    def binary(self, value, arm, role):
        expected = self.aliases[arm + "/" + role]
        self.check(value == expected, "actual process uses exact source-bound ELF alias: " + arm + "/" + role)
        return expected

    def launch(self, folder, allowed_exit=0):
        a = self.e.json(folder + "/command.json")
        b = self.e.json(folder + "/completion.json")
        for name, value in a.items():
            self.check(b.get(name) == value, "original process launch/completion agree: " + folder + "/" + name)
        self.check(type(b["pid"]) is int and b["pid"] > 0 and b["exit_code"] == allowed_exit
                   and b.get("timed_out", False) is False, "completed actual process: " + folder)
        start, end = dt.datetime.fromisoformat(b["started_at"]), dt.datetime.fromisoformat(b["ended_at"])
        self.check(start.tzinfo is not None and end.tzinfo is not None and end >= start,
                   "original process UTC interval: " + folder)
        self.processes[folder] = b
        return a, b

    def server(self, folder, arm, mode, role, storage):
        _, done = self.launch(folder, -9)
        ready = self.e.json(folder + "/started.json")
        for name, value in ready.items():
            self.check(done.get(name) == value, "server ready/stop fields agree: " + name)
        binary = self.binary(done["binary"], arm, "server")
        expected = [binary["path"], "127.0.0.1:0", "32"] + ([] if mode == "memory" else [storage, mode])
        self.check(done["argv"] == expected and done["cwd"] == storage
                   and done["effective_mode"] == mode and done["connection_limit"] == 32,
                   "actual service mode/directory and admission")
        self.check(done["affinity_cpus"] == self.affinity[role], "actual service role affinity")
        self.check(done["actual_stop_signal"] == "SIGKILL"
                   and done["launch_ns"] <= done["listening_ns"] <= done["stop_requested_ns"] <= done["ended_ns"],
                   "observed live service and SIGKILL/wait termination")
        self.check(type(done["port"]) is int and 0 < done["port"] < 65536, "actual assigned service port")
        stdout = self.e.read(folder + "/stdout.log").decode().splitlines()
        self.check(bool(stdout) and int(stdout[0].rsplit(":", 1)[1]) == done["port"], "port comes from original service stdout")
        self.exe(done["executable"], done["pid"], binary)
        return done

    def exe(self, value, pid, binary):
        self.check(value["pid"] == pid and value["actual_stat"] == binary["execution_stat"]
                   and value["prehashed_sha256"] == binary["sha256"]
                   and value["original_cargo_path"] == binary["original_path"], "actual PID executable inode/stat and original ELF identity")
        self.check(value["proc_exe"] == binary["path"], "actual /proc executable path")

    def sampling(self, folder, servers, driver, binary, result):
        expected = {name: (item["pid"], item["binary"]) for name, item in servers.items()}
        driver_role = "embedded" if not servers else "client"
        expected[driver_role] = (driver["pid"], binary)
        for suffix in ("ready-processes.json", "measured-processes.json"):
            sample = self.e.json(folder + "/measurement/" + suffix)
            self.check(set(sample["processes"]) == set(expected), "exact actual measured process roster")
            for role, value in sample["processes"].items():
                pid, elf = expected[role]
                self.check(value["pid"] == pid, "measurement PID belongs to actual launched role")
                self.exe(value["executable"], pid, elf)
                proc = driver if role == driver_role else servers[role]
                self.check(proc["launch_ns"] <= value["sample_begin_ns"] <= value["sample_end_ns"] <= proc["ended_ns"],
                           "sample occurs inside actual role lifetime")
        for phase, sample in result.get("phases", {}).items():
            self.check(set(sample["processes"]) == set(servers), "untimed phase has actual server roles only")
            for role, value in sample["processes"].items():
                process = servers[role]
                self.check(value["pid"] == process["pid"], "untimed phase PID agrees: " + phase)
                self.exe(value["executable"], process["pid"], process["binary"])

    def capture(self, stem, query):
        receipt = self.e.json(stem + ".capture.json")
        request_name, response_name = stem + ".request.bin", stem + ".response.bin"
        self.check(self.member(receipt["request_file"]) == request_name
                   and self.member(receipt["response_file"]) == response_name, "original capture paths")
        request, response = self.e.read(request_name), self.e.read(response_name)
        self.check(request == wire(query), "exact captured attempted public command")
        self.check(receipt["request"] == {"bytes": len(request), "sha256": sha(request)}
                   and receipt["response"] == {"bytes": len(response), "sha256": sha(response)}, "capture hashes bind actual originals")
        self.check(receipt["response_parse_complete"] is True and receipt["not_performance"] is True
                   and "error" not in receipt and receipt["finished_at"] >= receipt["started_at"], "complete original untimed response")
        self.record_capture(stem, receipt)
        return successful(one(response)), response

    def snapshot(self, folder, indices, expected=None):
        report = self.e.json(folder + "/result.json")
        self.check(report["indices"] == indices, "exact local/peer fixture indices")
        stem = folder + "/verify-samples-helper"
        rec = self.e.json(stem + ".capture.json")
        self.check(self.member(rec["request_file"]) == stem + ".request.bin"
                   and self.member(rec["response_file"]) == stem + ".response.bin", "helper sequence paths")
        rq, rp = self.e.read(stem + ".request.bin"), self.e.read(stem + ".response.bin")
        self.check(rec["request"] == {"bytes": len(rq), "sha256": sha(rq)}
                   and rec["response"] == {"bytes": len(rp), "sha256": sha(rp)}, "original helper full sequence hashes")
        self.check(rec["helper_complete"] is True and rec["not_performance"] is True and "error" not in rec,
                   "complete unchanged source-bound helper")
        self.record_capture(stem, rec)
        requests, responses = frames(rq), frames(rp)
        sequence = []
        for index in indices:
            for cohort in COHORTS[:4]:
                key = f"g:{cohort}:{index}"
                sequence += [(["TS.RANGE", key, "-", "+"], cohort, index), (["DUMP", key], cohort, index)]
        self.check(len(requests) == len(responses) == len(rec["requests"]) == len(sequence), "complete helper query/reply roster")
        receipts, helper_dumps = [], {}
        for position, ((query, cohort, index), request, response, row) in enumerate(zip(sequence, requests, responses, rec["requests"], strict=True)):
            start, end, node = request
            rs, re, actual = response
            self.check(rq[start:end] == wire(query) and words(node) == [str(x).encode() for x in query], "exact helper query order")
            self.check(row["request_offset"] == start and row["request_bytes"] == end - start
                       and row["response_start"] == rs and row["response_end"] == re
                       and row["response_parse_complete"] is True and "error" not in row, "actual helper boundaries and completion")
            successful(actual)
            points = point_rows(cohort, index)
            if position % 2 == 0:
                sample_range(actual, points, self.check)
            else:
                self.check(actual[0] == b"$" and isinstance(actual[1], bytes) and actual[1], "actual nonempty DUMP payload")
                key = query[1]
                helper_dumps[key] = actual[1]
                encoded = sample_bytes(points)
                receipts.append(dict(key=key, points=len(points), cohort=cohort,
                    exact_timestamp_float_bits_sha256=sha(encoded), dump_bytes=len(actual[1]),
                    dump_sha256=sha(actual[1]), native_sample_payload_bytes=len(encoded)))
        self.check(report["exact_timestamp_f64_checks"] == receipts, "helper bit/DUMP summary independently recomputed")
        keys = {f"g:{cohort}:{i}" for i in indices for cohort in COHORTS}
        self.check(set(report["keys"]) == keys, "full six-key per-index snapshot")
        answer = {}
        for key in sorted(keys):
            cohort, index = key.split(":")[1], int(key.split(":")[2])
            values = {}
            for kind, query in (("dump", ["DUMP", key]), ("range", ["TS.RANGE", key, "-", "+"])):
                stem = folder + "/" + key.replace(":", "_") + "." + kind
                node, raw = self.capture(stem, query)
                item = report["keys"][key][kind]
                self.check(self.member(item["file"]) == stem + ".response.bin"
                           and {k: item[k] for k in ("bytes", "sha256")} == {"bytes": len(raw), "sha256": sha(raw)}, "snapshot receipt binds original response")
                if kind == "dump":
                    self.check(node[0] == b"$" and isinstance(node[1], bytes) and node[1], "all source/rollup DUMP values exist")
                    if cohort in COHORTS[:4]:
                        self.check(node[1] == helper_dumps[key], "helper and complete snapshot DUMP agree")
                elif cohort in COHORTS[:4]:
                    sample_range(node, point_rows(cohort, index), self.check)
                if expected is not None:
                    self.check(raw == expected[key][kind], "full original snapshot equals independent baseline: " + key + "/" + kind)
                values[kind] = raw
            answer[key] = values
        return answer

    def oracle_control(self):
        folder = "untimed/oracle"
        state = self.e.json(folder + "/result.json")
        service = self.server(folder + "/server", "baseline", "memory", "coordinator", self.absolute(folder + "/state"))
        self.check(state["complete"] is True and state["source_arm"] == "baseline" and state["not_performance"] is True
                   and state["no_measured_coordinator_preuse"] is True, "independent standalone baseline oracle scope")
        snapshots = self.snapshot(folder + "/snapshots", [0, 1, 2, 3])
        self.check(state["states"] == self.e.json(folder + "/snapshots/result.json")["keys"], "standalone oracle snapshots bound")
        self.check(set(state["responses"]) == set(CASES), "all eight selected public oracle queries")
        answers = {}
        for workload, query in CASES.items():
            node, raw = self.capture(folder + "/" + workload, query)
            public_query(node, workload, self.check)
            row = state["responses"][workload]
            self.check(row["command"] == query and row["parsed"] == recorded(node), "full baseline public reply oracle")
            for kind, suffix, payload in (("request", ".request.bin", wire(query)), ("response", ".response.bin", raw)):
                self.check(self.member(row[kind + "_file"]) == folder + "/" + workload + suffix
                           and row[kind] == {"bytes": len(payload), "sha256": sha(payload)}, "baseline public original paths/bytes")
            answers[workload] = raw
        for phase in state["phases"].values():
            self.check(set(phase["processes"]) == {"oracle"}, "separate oracle process scope")
            item = phase["processes"]["oracle"]
            self.check(item["pid"] == service["pid"], "oracle PID belongs to independent baseline service")
            self.exe(item["executable"], service["pid"], service["binary"])
        self.capture_lifetime(folder, service)
        self.oracle = dict(states=snapshots, responses=answers, service=service)
        return dict(complete=True, source_arm="baseline", exact_series=24,
                    finite_point_cohorts=16, queries=len(answers), not_performance=True)

    def wal(self, file, mode, expected_path, *, workload=None, batches=None):
        value = self.e.json(file)
        self.check(value["mode"] == mode and value["path"] == expected_path and value["not_a_power_loss_test"] is True,
                   "actual WAL receipt mode/directory and scope")
        budget = 512 * 1024 * 1024
        self.check(value["budget_bytes"] == budget and value["validation_passed"] is True, "original WAL gate completed")
        if workload is not None:
            setup, per = (8192, 0) if workload == "kv-get" else (1048576, 256)
            self.check(value["source_v1_setup_bound"] == setup and value["source_v1_per_batch"] == per
                       and value["completed_batches"] == batches and value["calculated_bound"] == setup + per * batches,
                       "independent frozen source-v1 WAL arithmetic")
        if mode == "memory":
            self.check(value["exists"] is False and "sha256" not in value and "bytes" not in value, "Memory created no WAL")
        else:
            self.check(value["exists"] is True and value["magic_hex"] == b"NZSTATE1".hex()
                       and type(value["bytes"]) is int and 8 <= value["bytes"] <= budget
                       and value["stat"]["size"] == value["bytes"] and len(value["sha256"]) == 64,
                       "observed ordinary persistent WAL identity/size")
            if workload is not None:
                self.check(value["bytes"] <= value["calculated_bound"], "actual source-v1 bound respected")
        return value

    def kv_wire(self, folder, workload):
        report = self.e.json(folder + "/result.json")
        queries = [["GET", "g:kv"]] if workload == "kv-get" else [["SET", "g:kv", b"y" * 32], ["SET", "g:kv", b"x" * 32]]
        expected = [(b"$", b"x" * 32)] if workload == "kv-get" else [(b"+", b"OK"), (b"+", b"OK")]
        request = b"".join(wire(q) for q in queries)
        rows, sizes = report["batches"], []
        self.check(len(rows) == 3 and report["timed_commands_per_batch"] == len(queries)
                   and report["forbidden_capabilities_used"] is False and report["no_ip_tcp_overhead_claim"] is True, "three genuine KV-only untimed batches")
        for index, row in enumerate(rows):
            rq, rp = folder + f"/{index}.request.bin", folder + f"/{index}.response.bin"
            a, b = self.e.read(rq), self.e.read(rp)
            self.check(row["repetition"] == index and self.member(row["request_file"]) == rq
                       and self.member(row["response_file"]) == rp and a == request,
                       "actual KV control request sequence")
            self.check([x[2] for x in frames(b)] == expected and row["replies"] == [recorded(x) for x in expected], "every complete KV reply")
            self.check(row["request"] == {"bytes": len(a), "sha256": sha(a)}
                       and row["response"] == {"bytes": len(b), "sha256": sha(b)}
                       and row["not_performance"] is True and row["completed_ns"] >= row["started_ns"], "KV byte/interval receipt")
            sizes.append((len(a), len(b)))
        final, _ = self.capture(folder + "/final", ["GET", "g:kv"])
        self.check(final == (b"$", b"x" * 32) and len(set(sizes)) == 1, "wire controls preserve exact final value and stable byte counts")
        return dict(repetitions=3, commands_per_batch=len(queries), request_bytes_per_batch=sizes[0][0], response_bytes_per_batch=sizes[0][1], not_performance=True)

    def measurement(self, folder, arm, role, expected_argv, cpus):
        _, done = self.launch(folder + "/measurement")
        binary = self.binary(done["binary"], arm, role)
        self.check(done["argv"] == [binary["path"], *expected_argv] and done["cwd"] == self.absolute(folder + "/measurement")
                   and done["affinity_cpus"] == cpus and done["timeout_seconds"] == 90, "actual immutable driver invocation")
        lines = [line for line in self.e.read(folder + "/measurement/stdout.log").splitlines() if line.strip()]
        from hot_evidence_v1 import decode_json
        raw = self.e.json(folder + "/measurement/driver-raw.json")
        self.check(len(lines) == 3 and decode_json(lines[0]) == {"phase": "ready"}
                   and decode_json(lines[1]) == {"phase": "measured"} and decode_json(lines[2]) == raw,
                   "actual driver ready/run/measured/finish stdout")
        self.check(done["launch_ns"] <= done["release_ns"] <= done["measured_barrier_ns"] <= done["ended_ns"], "ordered live driver barriers")
        return done, binary, raw

    def kv(self, folder, cell, arm, milliseconds, untimed=False):
        row = self.e.json(folder + "/result.json")
        surface, mode, workload = cell["surface"], cell["mode"], cell["workload"]
        storage = self.absolute(folder + "/state")
        self.check(row["cell"] == cell and row["actual_arm"] == arm and row["mode"] == mode
                   and row["not_performance"] is untimed, "exact ordinary observation cell/source/scope")
        servers = {}
        if surface == "tcp":
            servers["service"] = self.server(folder + "/server-initial", arm, mode, "coordinator", storage)
        selected_arm = "baseline" if surface == "tcp" else arm
        role = "wire-driver" if surface == "tcp" else "native-driver" if surface == "native" else "commands-driver"
        target = str(servers["service"]["port"]) if servers else storage
        cpus = self.affinity["client" if surface == "tcp" else "coordinator"]
        done, binary, raw = self.measurement(folder, selected_arm, role,
            ["tcp" if surface == "tcp" else mode, target, workload, str(milliseconds)], cpus)
        self.binary(row["binary"], selected_arm, role)
        warmup = cell.get("warmup_batches", 4)
        maximum = cell.get("maximum_samples", 100000000)
        if mode != "memory" and workload == "kv-set":
            maximum = min(maximum, (512 * 1024 * 1024 - 1048576 - warmup * 256) // 256)
        self.check(done["environment"] == dict(POINTS=str(cell.get("points", 1024)),
            MIN_SAMPLES=str(cell.get("minimum_samples", 1000)), MAX_SAMPLES=str(maximum), MAX_MS="15000",
            WARMUP_BATCHES=str(warmup), HISTOGRAM=self.absolute(folder + "/measurement/histogram.txt"), INCREMENT="1"), "actual source-v1 driver fixture/cap environment")
        self.check(raw["workload"] == workload and raw["final_state_verified"] is True
                   and raw["debug_assertions"] is False and raw["completed_batches"] == raw["samples"] + warmup
                   and 0 < raw["samples"] <= maximum and row["maximum_samples"] == maximum, "actual functional driver completion and cap")
        checksum = kv_checksum() if workload.startswith("kv-") else native17_checksum()
        self.check(raw["final_checksum"] == checksum, "independent full final KV/range checksum")
        if workload.startswith("kv-"):
            self.check(raw["points"] == 0 and raw["hll_elements"] == 0 and raw["hll_encoding"] == "none", "unused capabilities absent from true KV fixture")
        else:
            self.check(untimed and workload == "ts-upsert-irregular" and raw["points"] == 17,
                       "only frozen Native functional TS control")
        self.sampling(folder, servers, done, binary, row)
        wire_result = None
        if surface == "tcp":
            wire_result = self.kv_wire(folder + "/wire-control", workload)
            self.capture_lifetime(folder + "/wire-control/final", servers["service"])
        wal_workload = workload if workload.startswith("kv-") else None
        before = self.wal(folder + "/wal-before-reopen.json", mode, storage + "/state.wal",
                          workload=wal_workload, batches=raw["completed_batches"])
        self.check(row["wal_before_reopen"] == before, "ordinary WAL before receipt independent of row summary")
        if mode != "memory":
            restarted = []
            if surface == "tcp":
                reopened = self.server(folder + "/server-reopen", arm, mode, "coordinator", storage)
                self.check(reopened["launch_ns"] >= servers["service"]["ended_ns"], "same-directory service restart follows actual SIGKILL/wait")
                target = str(reopened["port"])
                restarted.append(reopened)
            _, replay = self.launch(folder + "/reopen-driver")
            self.binary(replay["binary"], selected_arm, role)
            self.check(replay["argv"] == [binary["path"], "tcp" if surface == "tcp" else mode, target, workload, "1", str(raw["completed_batches"])]
                       and replay["cwd"] == self.absolute(folder + "/reopen-driver") and replay["affinity_cpus"] == cpus,
                       "actual read-only same-state reopen invocation, no reseed")
            from hot_evidence_v1 import decode_json
            original = decode_json(self.e.read(folder + "/reopen-driver/stdout.log"))
            self.check(original == self.e.json(folder + "/reopen-driver/raw.json")
                       == row["reopen"] == {"reopen_verified": True, "final_checksum": checksum}, "actual reopened full final value")
            after = self.wal(folder + "/wal-after-reopen.json", mode, storage + "/state.wal", workload=wal_workload, batches=raw["completed_batches"])
            self.check(row["wal_after_reopen"] == after and all(after[k] == before[k] for k in ("bytes", "sha256")), "read-only reopen preserved entire WAL receipt")
            self.persistence_order([done, *servers.values()], [before], restarted, [after], replay=replay)
        else:
            self.check("reopen" not in row and folder + "/reopen-driver/command.json" not in self.e.names,
                       "Memory does not fabricate persistence evidence")
        self.deleted_store(row, storage)
        return dict(functional=True, binary=binary, source_arm=arm, wire=wire_result,
                    persistent_reopen=mode != "memory", final_checksum=checksum,
                    WAL_body_independently_hashed=False,
                    WAL_scope="source-bound original size/hash/stat receipts; successfully deleted body unavailable")

    def deleted_store(self, row, storage):
        state = row["storage_body"]
        self.check(state["retained"] is False and state["deliberately_deleted_after_success"] is True
                   and state["original_path"] == storage and state["raw_wal_stat_and_sha_retained"] is True,
                   "explicit successful storage-body availability boundary")

    def transport(self, folder, workload):
        total = self.e.json(folder + "/result.json")
        query, expected = CASES[workload], self.oracle["responses"][workload]
        tuples, original_rows = [], []
        previous = None
        for repeat in range(3):
            sub = folder + "/" + str(repeat)
            row = self.e.json(sub + "/result.json")
            original_rows.append(row)
            public_rq, public_rp = self.e.read(sub + "/public.request.bin"), self.e.read(sub + "/public.response.bin")
            self.check(public_rq == wire(query) and public_rp == expected, "entire real proxied public command/reply equals standalone baseline")
            self.check(row["public_request"] == {"bytes": len(public_rq), "sha256": sha(public_rq)}
                       and row["public_response"] == {"bytes": len(public_rp), "sha256": sha(public_rp)}, "original public transport byte identities")
            self.check(row["repetition"] == repeat and row["request_error"] is None and row["transport_error"] is None
                       and row["active_connections_at_record"] == 0 and row["not_performance"] is True
                       and len(row["connections"]) == 1, "one complete real peer connection per untimed public query")
            if previous is not None:
                self.check(row["started_ns"] >= previous, "three separate sequential connection observations")
            previous = row["completed_ns"]
            connection = row["connections"][0]
            rq, rp = sub + "/connection-0.request.bin", sub + "/connection-0.response.bin"
            self.check(connection["index"] == 0 and self.member(connection["request_file"]) == rq
                       and self.member(connection["response_file"]) == rp and connection["error"] is None
                       and connection["decode_error"] is None, "actual error-free peer stream identity")
            a, b = self.e.read(rq), self.e.read(rp)
            calls = [words(x[2]) for x in frames(a)]
            answers = [successful(x[2]) for x in frames(b)]
            names = [x[0] for x in calls]
            expected_names = [b"EVAL_RO"] if workload == "queryindex" else [b"MULTI", b"ACL", b"EVAL_RO", b"EXEC"]
            self.check(names == expected_names and len(answers) == len(calls), "real EVAL_RO/ACL/transaction request and reply roster")
            self.check(connection["command_names"] == [x.decode() for x in names]
                       and connection["argv_hex"] == [[x.hex() for x in call] for call in calls], "decoded original peer commands match saved view")
            call = calls[names.index(b"EVAL_RO")]
            self.check(len(call) >= 6 and call[2] == b"0" and sha(call[1]) == self.source["query_lua_sha256"], "exact original product Lua script and key count")
            if workload != "queryindex":
                self.check(calls[0] == [b"MULTI"] and calls[1] == [b"ACL", b"GETUSER", b"default"] and calls[-1] == [b"EXEC"], "actual current public data caller ACL transaction")
                self.check(answers[:3] == [(b"+", b"OK"), (b"+", b"QUEUED"), (b"+", b"QUEUED")]
                           and answers[3][0] == b"*" and len(answers[3][1]) == 2, "complete successful peer transaction replies")
            self.check(row["started_ns"] <= connection["accepted_at_ns"] <= connection["completed_at_ns"] <= row["completed_ns"], "actual accept/complete interval")
            endpoint = connection["coordinator_endpoint"]
            self.check(len(endpoint) == 2 and endpoint[0] == "127.0.0.1" and type(endpoint[1]) is int and 0 < endpoint[1] < 65536, "actual loopback coordinator endpoint")
            for event in connection["close_events"]:
                self.check(event["side"] in ("coordinator", "peer") and event["event"] in ("read_closed", "shutdown_closed", "destination_closed")
                           and event["errno"] in (32, 104, 107), "preserved original permitted close/reset event")
            self.check(connection["request"] == {"bytes": len(a), "sha256": sha(a)}
                       and connection["response"] == {"bytes": len(b), "sha256": sha(b)}, "actual complete peer stream byte totals")
            tuples.append((len(a), len(b)))
        self.check(len(set(tuples)) == 1 and total["repetitions"] == 3 and total["connections"] == 3
                   and total["peer_request_bytes_per_query"] == tuples[0][0]
                   and total["peer_response_bytes_per_query"] == tuples[0][1]
                   and total["all_raw_records"] == original_rows and total["not_performance"] is True
                   and total["transport"] == "existing EVAL_RO" and total["new_tcp_stream_per_query"] is True,
                   "independently recomputed complete peer network totals")
        return dict(repetitions=3, connections=3, request_bytes_per_query=tuples[0][0], response_bytes_per_query=tuples[0][1],
                    not_performance=True, timed_socket_streams_independently_captured=False)

    def ts(self, folder, cell, arm, milliseconds):
        row = self.e.json(folder + "/result.json")
        workload, mode = cell["workload"], cell["mode"]
        self.check(self.oracle is not None, "standalone original baseline oracle required before distributed observations")
        self.check(row["cell"] == cell and row["actual_arm"] == arm and row["mode"] == mode
                   and row["not_performance"] is False and row["final_state_verified"] is True, "exact distributed observation scope")
        storage, servers = self.absolute(folder + "/state"), {}
        for role in ("coordinator", "peer"):
            servers[role] = self.server(folder + "/" + role + "-initial", arm, mode, role, storage + "/" + role)
        for role, indices in (("coordinator", [0, 2]), ("peer", [1, 3])):
            snapshot_folder = folder + "/" + role + "-seed-snapshot"
            self.snapshot(snapshot_folder, indices, self.oracle["states"])
            self.capture_lifetime(snapshot_folder, servers[role])
        network = self.transport(folder + "/transport", workload)
        _, direct = self.capture(folder + "/direct-preflight", CASES[workload])
        self.capture_lifetime(folder + "/direct-preflight", servers["coordinator"])
        self.check(direct == self.oracle["responses"][workload], "direct preflight agrees after observer terminated")
        request, expected = self.e.read(folder + "/inputs/request.bin"), self.e.read(folder + "/inputs/oracle.bin")
        self.check(request == wire(CASES[workload]) and expected == self.oracle["responses"][workload], "timed driver immutable request/full response oracle inputs")
        done, binary, raw = self.measurement(folder, "baseline", "network-driver",
            [str(servers["coordinator"]["port"]), self.absolute(folder + "/inputs/request.bin"),
             self.absolute(folder + "/inputs/oracle.bin"), str(milliseconds), "200", "15000", "1000", "1000000",
             self.absolute(folder + "/measurement/histogram.txt"), "5000"], self.affinity["client"])
        self.check(done["environment"] == {}, "network driver has no hidden shared-fixture environment")
        self.check(raw["verified_responses"] == raw["requests"] and raw["final_response_verified"] is True
                   and raw["request_bytes_per_op"] == len(request) and raw["response_bytes_per_op"] == len(expected)
                   and raw["request_bytes"] == raw["requests"] * len(request)
                   and raw["response_bytes"] == raw["requests"] * len(expected), "every timed request/full reply source-bound check and exact client byte denominator")
        self.sampling(folder, servers, done, binary, row)
        before = {}
        for role, indices in (("coordinator", [0, 2]), ("peer", [1, 3])):
            snapshot_folder = folder + "/" + role + "-final-snapshot"
            self.snapshot(snapshot_folder, indices, self.oracle["states"])
            self.capture_lifetime(snapshot_folder, servers[role])
            before[role] = self.wal(folder + "/" + role + "-wal-before-reopen.json", mode, storage + "/" + role + "/state.wal")
        self.check(row["wal_before_reopen"] == before and sum(x.get("bytes", 0) for x in before.values()) <= 512 * 1024 * 1024,
                   "actual combined two-node WAL budget")
        if mode != "memory":
            after, restarted = {}, []
            for role, indices in (("coordinator", [0, 2]), ("peer", [1, 3])):
                reopened = self.server(folder + "/" + role + "-reopen", arm, mode, role, storage + "/" + role)
                restarted.append(reopened)
                self.check(reopened["launch_ns"] >= servers[role]["ended_ns"], "each restarted node follows original SIGKILL/wait")
                snapshot_folder = folder + "/" + role + "-reopen-snapshot"
                self.snapshot(snapshot_folder, indices, self.oracle["states"])
                self.capture_lifetime(snapshot_folder, reopened)
                after[role] = self.wal(folder + "/" + role + "-wal-after-reopen.json", mode, storage + "/" + role + "/state.wal")
                self.check(all(after[role][k] == before[role][k] for k in ("bytes", "sha256")), "reopened node preserved entire ordinary WAL identity")
            node, response = self.capture(folder + "/reopen-public", CASES[workload])
            for service in restarted:
                self.capture_lifetime(folder + "/reopen-public", service)
            meta = self.e.json(folder + "/reopen-public.json")
            self.check(response == expected and meta["command"] == CASES[workload] and meta["reply"] == recorded(node)
                       and meta["restored_topology_only"] is True and meta["state_reseeded"] is False
                       and meta["coordinator_path"] == storage + "/coordinator" and meta["peer_path"] == storage + "/peer"
                       and meta["mode"] == mode, "full public query after same-state reopen/topology restoration only")
            self.check(row["wal_after_reopen"] == after and sum(x["bytes"] for x in after.values()) <= 512 * 1024 * 1024,
                       "actual combined read-only reopened WAL budget")
            self.persistence_order([done, *servers.values()], list(before.values()), restarted, list(after.values()))
        else:
            self.check("wal_after_reopen" not in row and folder + "/reopen-public.json" not in self.e.names,
                       "Memory does not invent two-node persistent reopen")
        self.deleted_store(row, storage)
        return dict(functional=True, binary=binary, source_arm=arm, wire=network,
                    persistent_reopen=mode != "memory", full_original_snapshots=True,
                    timed_full_replies="enforced by frozen actual driver source/ELF; every socket body not independently archived",
                    WAL_body_independently_hashed=False)
