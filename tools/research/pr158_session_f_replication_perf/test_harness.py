"""Inert synthetic controls for the harness, not product/performance evidence."""
import copy
import io
import json
from pathlib import Path
import tempfile
import unittest

import checks
import run

HERE = Path(__file__).resolve().parent
PLAN = json.loads((HERE / "plan.json").read_text())


def snapshot():
    identity = "a" * 40
    return {
        "primary_info": {"role": "master", "master_repl_offset": "200", "connected_slaves": "1", "master_replid": identity,
                         "slave0": "ip=127.0.0.1,port=7001,state=online,offset=190,lag=0"},
        "primary_role": ["master", 205, [["127.0.0.1", "7001", "200"]]],
        "primary_clients": [{"id": "10", "flags": "S", "addr": "127.0.0.1:5000", "laddr": "127.0.0.1:7000"}],
        "replica_info": {"role": "slave", "master_host": "127.0.0.1", "master_port": "7000", "master_link_status": "up",
                         "slave_read_only": "1", "master_replid": identity, "connected_slaves": "0", "slave_repl_offset": "210"},
        "replica_role": ["slave", "127.0.0.1", 7000, "connected", 215],
        "replica_clients": [{"id": "20", "flags": "M", "addr": "127.0.0.1:7000", "laddr": "127.0.0.1:5000"}]}


def synthetic_receipt(directory):
    """Public-contract fixture only; deliberately no socket or database launch."""
    case = PLAN["cases"][4]
    cycles, samples = 1000, 32000
    commands, generation = 512000, 512064
    values, request, response = checks.replay_final(generation)
    for label in ("final-primary", "final-replica"):
        for suffix, value in (("request", request), ("expected", response), ("response", response)):
            (directory / f"{label}.{suffix}.bin").write_bytes(value)
    for name, upper, count in (("local", 1000, samples), ("wait", 2000, cycles), ("cycle", 3000, cycles)):
        (directory / (name + ".hist")).write_text(f"{upper} {count}\n")
    data = commands * len(checks.wire("SET", checks.key(0), "0" * 32))
    waiting = cycles * len(checks.wire("WAIT", "1", "5000"))
    observing = cycles * 2 * len(checks.wire("INFO", "replication"))
    total = data + waiting + observing
    with (directory / "offsets.csv").open("w") as stream:
        stream.write("window,before,target,applied,polls,request_bytes\n")
        for index in range(cycles):
            before, target = 2000000 + index * 64512, 2000000 + (index + 1) * 64512
            stream.write(f"{index},{before},{target},{target},1,{total // cycles}\n")
    result = {"seconds": 5.0, "cycles": cycles, "local_samples": samples, "data_commands": commands,
              "data_writes": commands, "commands_per_second": commands / 5, "final_generation": generation,
              "final_state": values, "reportable": True, "final_state_verified": True, "replica_verified": True,
              "debug_assertions": False, "cycle_samples": cycles, "wait_samples": cycles,
              "local_p99_us": 1.0, "wait_p99_us": 2.0, "cycle_p99_us": 3.0,
              "data_request_bytes": data, "data_response_bytes": commands * 5,
              "wait_request_bytes": waiting, "wait_response_bytes": cycles * 4,
              "observer_request_bytes": observing, "observer_response_bytes": cycles * 1000,
              "offset_queries": cycles * 2, "total_request_bytes": total,
              "max_window_request_bytes": total // cycles, "max_offset_delta": 64512,
              "pipeline": 16, "window_batches": 32, "keys": 64, "value_bytes": 32,
              "min_windows": 1000, "min_seconds": 5, "max_seconds": PLAN["max_cell_seconds"]}
    (directory / "driver-result.json").write_text(json.dumps(result))
    return case, result


class HarnessControls(unittest.TestCase):
    def test_controller_parses_binary_arrays_and_explicit_errors(self):
        peer = object.__new__(run.Peer)
        peer.reader, peer.trace = io.BytesIO(b"*3\r\n$3\r\na\x00b\r\n:1\r\n-READONLY fixture\r\n"), None
        response = peer.reply()
        self.assertEqual(response[:2], [b"a\x00b", 1])
        self.assertIsInstance(response[2], run.RespError)
        self.assertEqual(str(response[2]), "READONLY fixture")

    def test_controller_rejects_truncated_resp(self):
        peer = object.__new__(run.Peer)
        peer.reader, peer.trace = io.BytesIO(b"$4\r\nabc"), None
        with self.assertRaises(RuntimeError):
            peer.reply()

    def test_total_cpu_retains_both_services_client_and_controller(self):
        before = {"monotonic_ns": 0, "cpu_ns": dict.fromkeys(("primary", "replica", "client", "controller"), 10),
                  "memory": {name: {"smaps_rollup_kib": {"Rss": 5, "Pss": 3}} for name in ("primary", "replica", "client", "controller")}}
        after = copy.deepcopy(before)
        after["monotonic_ns"] = 1000000000
        after["cpu_ns"].update(primary=110, replica=210, client=310, controller=410)
        result = run.charges(before, after, 10)
        self.assertEqual((result["service_cpu_per_command"], result["client_cpu_per_command"], result["total_cpu_per_command"]), (30, 30, 100))
        self.assertEqual((result["after_total_rss_kib"], result["after_total_pss_kib"]), (20, 12))

    def test_binary_resp_length_is_bytes(self):
        self.assertEqual(checks.wire(b"SET", b"a\x00", b"\r\n\xff"), b"*3\r\n$3\r\nSET\r\n$2\r\na\x00\r\n$3\r\n\r\n\xff\r\n")

    def test_info_rejects_duplicate_fields(self):
        with self.assertRaises(RuntimeError):
            checks.info_fields(b"role:master\r\nrole:slave\r\n")

    def test_role_allows_forward_progress_between_observations(self):
        self.assertEqual(checks.check_snapshot(snapshot(), 7000, 7001)["replica_offset"], 210)

    def test_role_wrong_upstream_is_rejected(self):
        changed = snapshot()
        changed["replica_role"][2] = 7777
        with self.assertRaises(RuntimeError):
            checks.check_snapshot(changed, 7000, 7001)

    def test_role_shape_cannot_be_ignored(self):
        changed = snapshot()
        changed["primary_role"] = ["master"]
        with self.assertRaises(RuntimeError):
            checks.check_snapshot(changed, 7000, 7001)

    def test_transport_reconnect_is_rejected(self):
        before = checks.check_snapshot(snapshot(), 7000, 7001)
        after = copy.deepcopy(before)
        after["replica_transport"]["id"] = "21"
        with self.assertRaises(RuntimeError):
            checks.check_continuity(before, after)

    def test_first_offset_one_is_not_eviction(self):
        fields = {"master_repl_offset": "1048576", "repl_backlog_size": "1048576",
                  "repl_backlog_histlen": "1048576", "repl_backlog_first_byte_offset": "1"}
        with self.assertRaises(RuntimeError):
            checks.check_history(fields, fields, True)
        fields.update(master_repl_offset="2048576", repl_backlog_first_byte_offset="1000001")
        self.assertTrue(checks.check_history(fields, fields, True)["mature"])

    def test_incoherent_published_history_is_rejected(self):
        fields = {"master_repl_offset": "2048576", "repl_backlog_size": "1048576",
                  "repl_backlog_histlen": "1048576", "repl_backlog_first_byte_offset": "999999"}
        with self.assertRaises(RuntimeError):
            checks.check_history(fields, fields, True)

    def test_generation_replay_matches_full_small_history(self):
        current = [0] * 64
        for generation in range(401):
            if generation:
                current[(generation - 1) % 64] = generation
            self.assertEqual(checks.replay_final(generation)[0], current)

    def test_all_key_generations_advance_each_set_and_mixed_window(self):
        for warmup, writes_per_window in ((64, 512), (32, 256)):
            before = checks.replay_final(warmup)[0]
            after = checks.replay_final(warmup + writes_per_window)[0]
            self.assertTrue(all(new > old for old, new in zip(before, after)))

    def test_median_cancellation_is_blocked_by_dispersion(self):
        fields = ("commands_per_second", "service_cpu_per_command", "client_cpu_per_command", "total_cpu_per_command",
                  "local_p99_us", "cycle_p99_us", "wait_p99_us")
        pairs = [(dict.fromkeys(fields, 1), dict.fromkeys(fields, ratio)) for ratio in (.1, .1, .1, 1.9, 1.9, 1.9)]
        summary = checks.paired_summary(pairs, PLAN, True)
        self.assertTrue(all(row["median_passed"] for row in summary["metrics"].values()))
        self.assertFalse(summary["passed"])
        self.assertFalse(summary["metrics"]["throughput"]["dispersion_passed"])

    def test_arm_order_balanced_after_case_rotation(self):
        orders = {case["id"]: [] for case in PLAN["cases"]}
        for pair, case, arms in checks.schedule(PLAN["cases"], 6):
            orders[case["id"]].append(arms[0])
        self.assertTrue(all(order.count("A") == order.count("B") == 3 for order in orders.values()))

    def test_raw_complete_receipt_is_independently_consistent(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            case, expected = synthetic_receipt(directory)
            self.assertEqual(checks.verify_driver(directory, case, PLAN), expected)

    def test_lost_measured_writes_cannot_pass_final_state(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            case, _ = synthetic_receipt(directory)
            (directory / "final-replica.response.bin").write_bytes(checks.replay_final(64)[2])
            with self.assertRaises(RuntimeError):
                checks.verify_driver(directory, case, PLAN)

    def test_offset_observer_does_not_replace_completed_prefix(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            case, _ = synthetic_receipt(directory)
            path = directory / "offsets.csv"
            path.write_text(path.read_text().replace("0,2000000,2064512,2064512,1,", "0,2000000,2064512,2064511,1,", 1))
            with self.assertRaises(RuntimeError):
                checks.verify_driver(directory, case, PLAN)

    def test_raw_histogram_population_cannot_be_forged_by_summary(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            case, _ = synthetic_receipt(directory)
            (directory / "wait.hist").write_text("2000 999\n")
            with self.assertRaises(RuntimeError):
                checks.verify_driver(directory, case, PLAN)


if __name__ == "__main__":
    unittest.main()
