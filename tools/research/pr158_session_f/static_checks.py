#!/usr/bin/env python3
"""Receipt/analysis checks only. Never start a compiler, server or wire client."""

import argparse
import ast
from collections import Counter
from contextlib import nullcontext, redirect_stdout
import copy
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
VALIDATION = Path(__file__).resolve().parent
sys.path.insert(0, str(VALIDATION))
import cluster_perf as perf
import cluster_perf_receipts as receipts


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


RUSTC = ("rustc 1.100.0 (0ef1bc386 2026-11-09)\n"
         "binary: rustc\ncommit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n"
         "commit-date: 2026-11-09\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\nLLVM version: 23.1.5\n")
CORE_FEATURES = ["fixed-clock", "json", "key-watch", "persistence", "probabilistic", "search", "timeseries", "vector"]
SERVICE_FEATURES = ["default", "probabilistic", "sentinel", "timeseries", "vector"]


class ReceiptChecks(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="cluster-receipt-static-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.source = self.root / "driver.rs"
        self.source.write_text("// Synthetic source identity fixture; never compiled.\n")
        self.h = SimpleNamespace(common=SimpleNamespace(digest=digest), paths=[self.source])

    def build(self, name="arm", changed=False):
        root = self.root / name
        root.mkdir()
        deps = root / "deps"
        deps.mkdir()
        files = {}
        for label, filename in (("core_rlib", "libnazo_state-core.rlib"),
                                ("service_rlib", "libnazo_state_server-service.rlib"),
                                ("dependency", "libdependency-shared.rlib")):
            path = deps / filename
            path.write_bytes(("synthetic:" + label + (":changed" if changed and label != "dependency" else "")).encode())
            files[label] = dict(path=str(path), sha256=digest(path))
        server = root / "server"
        server.write_bytes(b"synthetic server artifact: changed" if changed else b"synthetic server artifact: parent")
        artifacts = []
        for target, role, features in (("nazo_state", "core_rlib", CORE_FEATURES),
                                       ("nazo_state_server", "service_rlib", SERVICE_FEATURES),
                                       ("nazo-state-server", "server", SERVICE_FEATURES)):
            path = str(server) if role == "server" else files[role]["path"]
            artifacts.append(dict(reason="compiler-artifact", target=dict(name=target, kind=["bin" if role == "server" else "lib"],
                                  edition="2024"), features=list(features), filenames=[path],
                                  executable=path if role == "server" else None,
                                  profile=dict(opt_level="3", debuginfo=0, debug_assertions=False, overflow_checks=False, test=False)))
            if role != "server":
                files[role]["features"] = list(features)
        manifest = dict(head=("b" if changed else "a") * 40, head_tree="c" * 40,
                        source_diff_sha256="d" * 64, source_sha256={"Cargo.lock": "e" * 64, "Cargo.toml": "f" * 64},
                        command=["/toolchain/cargo", "build", "--offline", "--locked", "--release", "-p", "nazo-state-server", "--bin", "nazo-state-server"],
                        environment=dict(receipts.B_PROFILE_ENV, CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="2", CARGO_TARGET_DIR=str(root)),
                        artifacts=artifacts, rustc=RUSTC, complete=True, exit_code=0, sources_unchanged=True,
                        dependency_directory=str(deps), core_rlib=files["core_rlib"], service_rlib=files["service_rlib"],
                        frozen_dependencies={Path(v["path"]).name: v["sha256"] for v in files.values()},
                        server=dict(path=str(server), sha256=digest(server)), driver_source_sha256="0" * 64)
        return root / "manifest.json", manifest

    def identify(self, path, manifest):
        path.write_text(json.dumps(manifest, indent=3) + "\n")
        return receipts.identify(Path(manifest["server"]["path"]), path, self.h)

    def wire(self):
        binary = self.root / "wire"
        binary.write_bytes(b"synthetic standalone wire artifact; never executed")
        receipt = dict(schema=receipts.WIRE_SCHEMA, complete=True, exit_code=0, source_unchanged=True,
                       rustc=RUSTC, environment={}, source=dict(path=str(self.source), sha256=digest(self.source)),
                       binary=dict(path=str(binary), sha256=digest(binary)),
                       command=["/toolchain/rustc", "--edition=2024", "--cfg", "wire_only", "--check-cfg", "cfg(wire_only)",
                                "-C", "opt-level=3", "-C", "lto=off", "-C", "debuginfo=0", "-C", "codegen-units=128",
                                str(self.source), "-o", str(binary)])
        path = self.root / "wire.json"
        path.write_text(json.dumps(receipt, indent=1) + "\n")
        return binary, path, receipt

    def test_b_native_probe_hash_is_not_a_wire_hash(self):
        path, manifest = self.build()
        identity = self.identify(path, manifest)
        self.assertEqual(identity["receipt_schema"], receipts.B_SCHEMA)
        self.assertIsNone(identity["wire_driver_sha256"])
        self.assertEqual(len(identity["verified_dependency_files"]), 3)
        self.assertNotEqual(manifest["driver_source_sha256"], digest(self.source))

    def test_all_global_profile_overrides_must_match(self):
        _, manifest = self.build()
        for key in receipts.B_PROFILE_ENV:
            with self.subTest(key=key):
                changed = copy.deepcopy(manifest)
                changed["environment"][key] = "256" if key.endswith("CODEGEN_UNITS") else "incorrect"
                with self.assertRaisesRegex(RuntimeError, "O3/LTO-off/debug-0/global-CGU-128"):
                    receipts.receipt_contract(changed)

    def test_artifact_profile_and_package_override_contradictions_rejected(self):
        _, manifest = self.build()
        for index in range(3):
            with self.subTest(target=index):
                changed = copy.deepcopy(manifest)
                changed["artifacts"][index]["profile"]["debug_assertions"] = True
                with self.assertRaisesRegex(RuntimeError, "artifact profile"):
                    receipts.receipt_contract(changed)
        manifest["command"] += ["--config", "profile.release.package.nazo-state-server.codegen-units=256"]
        with self.assertRaisesRegex(RuntimeError, "package overrides"):
            receipts.receipt_contract(manifest)

    def test_complete_feature_union_is_compared(self):
        _, manifest = self.build()
        base = receipts.receipt_contract(manifest)
        manifest["core_rlib"]["features"].remove("search")
        with self.assertRaisesRegex(RuntimeError, "features differ"):
            receipts.receipt_contract(manifest)
        manifest["artifacts"][0]["features"].remove("search")
        changed = receipts.receipt_contract(manifest)
        with self.assertRaisesRegex(RuntimeError, "artifacts"):
            receipts.require_comparable(dict(baseline=dict(contract=base), candidate=dict(contract=changed)))

    def test_compiler_identity_is_compared(self):
        _, manifest = self.build()
        base = receipts.receipt_contract(manifest)
        manifest["rustc"] = manifest["rustc"].replace("23.1.5", "23.1.6")
        changed = receipts.receipt_contract(manifest)
        with self.assertRaisesRegex(RuntimeError, "rustc"):
            receipts.require_comparable(dict(baseline=dict(contract=base), candidate=dict(contract=changed)))

    def test_changed_core_and_service_outputs_can_be_compared(self):
        a_path, a = self.build("parent")
        b_path, b = self.build("candidate", changed=True)
        identities = dict(baseline=self.identify(a_path, a), candidate=self.identify(b_path, b))
        receipts.require_comparable(identities)
        self.assertNotEqual(identities["baseline"]["sha256"], identities["candidate"]["sha256"])
        self.assertEqual(len(identities["baseline"]["contract"]["frozen_dependency_sha256"]), 1)

    def test_actual_dependency_corruption_and_dependency_drift_rejected(self):
        path, manifest = self.build()
        parent = self.identify(path, manifest)
        dependency = Path(manifest["dependency_directory"]) / "libdependency-shared.rlib"
        dependency.write_bytes(b"different dependency")
        with self.assertRaisesRegex(RuntimeError, "frozen dependency differs"):
            self.identify(path, manifest)
        manifest["frozen_dependencies"][dependency.name] = digest(dependency)
        candidate = self.identify(path, manifest)
        with self.assertRaisesRegex(RuntimeError, "frozen_dependency_sha256"):
            receipts.require_comparable(dict(baseline=parent, candidate=candidate))

    def test_only_two_exact_implementation_outputs_are_exempt(self):
        _, manifest = self.build()
        extra = "libnazo_state_other-dependency.rlib"
        manifest["frozen_dependencies"][extra] = "9" * 64
        contract = receipts.receipt_contract(manifest)
        self.assertEqual(contract["frozen_dependency_sha256"][extra], "9" * 64)
        del manifest["frozen_dependencies"][Path(manifest["core_rlib"]["path"]).name]
        with self.assertRaisesRegex(RuntimeError, "original frozen dependency map"):
            receipts.receipt_contract(manifest)

    def test_compact_and_b_schemas_cannot_be_relabelled_as_equal(self):
        _, manifest = self.build()
        b = receipts.receipt_contract(manifest)
        compact = receipts.receipt_contract(dict(comparison_contract=dict(profile=b["profile"],
                    rustc=RUSTC, features=SERVICE_FEATURES, compiler_environment=b["compiler_environment"])))
        with self.assertRaisesRegex(RuntimeError, "schemas differ"):
            receipts.require_comparable(dict(baseline=dict(contract=b), candidate=dict(contract=compact)))

    def test_legacy_bounded_contract_is_preserved_as_service_cgu_256(self):
        _, manifest = self.build()
        legacy = dict(profile="bounded", checked_in_release_profile=dict(lto="thin", debug=1, **{"codegen-units": 1}),
                      rustc=RUSTC, service_codegen_units=256, driver_source_sha256=digest(self.source),
                      wrapper_sha256="1" * 64, environment={}, artifacts=dict(server=manifest["artifacts"]))
        contract = receipts.receipt_contract(legacy)
        self.assertEqual(contract["schema"], receipts.LEGACY_SCHEMA)
        self.assertEqual(contract["declared_contract"]["service_codegen_units"], 256)
        self.assertNotEqual(contract["schema"], receipts.B_SCHEMA)

    def test_independent_wire_works_without_inventing_a_b_wire_build(self):
        path, manifest = self.build()
        identity = self.identify(path, manifest)
        arms = dict(baseline=identity, candidate=identity)
        binary, wire_path, _ = self.wire()
        with self.assertRaisesRegex(RuntimeError, "require --wire-receipt"):
            receipts.identify_wire(binary, None, arms, self.h)
        wire = receipts.identify_wire(binary, wire_path, arms, self.h)
        self.assertEqual(wire["receipt_schema"], receipts.WIRE_SCHEMA)

    def test_wrong_wire_source_cfg_and_extern_rejected(self):
        binary, path, original = self.wire()
        bad_source = copy.deepcopy(original)
        bad_source["source"]["sha256"] = "f" * 64
        path.write_text(json.dumps(bad_source))
        with self.assertRaisesRegex(RuntimeError, "source differs"):
            receipts.identify_wire(binary, path, {}, self.h)
        for command, error in (([v for v in original["command"] if v != "wire_only"], "wire_only"),
                               (original["command"] + ["--extern", "nazo_state=/fake.rlib"], "explicit contract extension"),
                               (original["command"] + ["-C", "codegen-units=256"], "duplicate")):
            with self.subTest(error=error):
                wrong = copy.deepcopy(original)
                wrong["command"] = command
                path.write_text(json.dumps(wrong))
                with self.assertRaises(RuntimeError):
                    receipts.identify_wire(binary, path, {}, self.h)

    def test_original_receipt_bytes_are_retained_and_races_rejected(self):
        path, manifest = self.build()
        identity = self.identify(path, manifest)
        binary, wire_path, _ = self.wire()
        wire = receipts.identify_wire(binary, wire_path, {}, self.h)
        arms = dict(baseline=copy.deepcopy(identity), candidate=copy.deepcopy(identity))
        destination = self.root / "retained"
        receipts.retain_receipts(destination, arms, wire)
        self.assertEqual((destination / "baseline.json").read_bytes(), path.read_bytes())
        self.assertEqual((destination / "wire.json").read_bytes(), wire_path.read_bytes())
        path.write_text(path.read_text() + " ")
        with self.assertRaisesRegex(RuntimeError, "receipt changed"):
            receipts.retain_receipts(self.root / "race", arms, wire)

    def test_schedule_has_balanced_orders_for_every_case(self):
        cells = perf.schedule(SimpleNamespace(seed=158, aa_blocks=2, ab_blocks=2))
        self.assertEqual(len(cells), 64)
        self.assertTrue(all(c["stage"] == "aa" for c in cells[:32]))
        for stage in ("aa", "ab"):
            for surface, workload, clients in perf.CASES:
                selected = [c for c in cells if (c["stage"], c["surface"], c["workload"], c["clients"])
                            == (stage, surface, workload, clients)]
                starts = {c["arm"] for c in selected if c["position"] == 0}
                self.assertEqual(starts, {"A1", "A2"} if stage == "aa" else {"A", "B"})

    def test_pooled_histogram_uses_counts_and_nearest_rank(self):
        common = perf.load_module("cluster_receipt_static_common", REPO / "tools/redis_compat/pr158_performance/run.py")
        hist_a = self.root / "client-0.hist"
        hist_b = self.root / "client-1.hist"
        hist_a.write_text("1000 995\n")
        hist_b.write_text("10000 5\n")
        pooled = Counter()
        pooled.update(perf.load_histogram(hist_a))
        pooled.update(perf.load_histogram(hist_b))
        self.assertEqual(sum(pooled.values()), 1000)
        self.assertEqual(common.quantile(pooled, 99), 1.0)
        pooled[10000] += 6
        self.assertEqual(common.quantile(pooled, 99), 10.0)

    def test_strict_default_still_rejects_a_four_logical_two_physical_runner(self):
        args = SimpleNamespace(owner_cpus=None, peer_cpus=None, client_cpus=None,
                               clients=[1, 4], allow_cpu_sharing=False)
        siblings = lambda cpu: "0,1" if cpu < 2 else "2,3"
        with patch.object(perf.os, "sched_getaffinity", return_value={0, 1, 2, 3}), \
             patch.object(perf, "physical_cpu_key", side_effect=siblings):
            with self.assertRaisesRegex(RuntimeError, "need 6 physical cores"):
                perf.cpu_masks(args, self.h)

    def test_shared_runner_groups_and_round_robin_are_explicit(self):
        args = SimpleNamespace(owner_cpus=None, peer_cpus=None, client_cpus=None,
                               clients=[1, 2, 4], allow_cpu_sharing=True)
        siblings = lambda cpu: "0,1" if cpu < 2 else "2,3"
        with patch.object(perf.os, "sched_getaffinity", return_value={0, 1, 2, 3}), \
             patch.object(perf, "physical_cpu_key", side_effect=siblings):
            masks = perf.cpu_masks(args, self.h)
            self.assertEqual(masks, dict(owner=[0], peer=[1], client=[2, 3]))
            evidence = perf.cpu_evidence(args, masks)
        self.assertEqual(evidence["logical_group_overlap"], {"owner/peer": [], "owner/client": [], "peer/client": []})
        self.assertEqual(evidence["physical_group_overlap"]["owner/peer"], ["0,1"])
        self.assertEqual(evidence["client_assignments"]["4"]["logical_cpus"], [2, 3, 2, 3])
        self.assertEqual(evidence["client_assignments"]["4"]["unique_physical_cores"], 1)
        self.assertEqual(evidence["mode"], "explicit-cpu-sharing-opt-in")

    def test_two_cpu_fallback_records_logical_group_overlap(self):
        args = SimpleNamespace(owner_cpus=None, peer_cpus=None, client_cpus=None,
                               clients=[1, 2], allow_cpu_sharing=True)
        with patch.object(perf.os, "sched_getaffinity", return_value={0, 1}), \
             patch.object(perf, "physical_cpu_key", side_effect=str):
            masks = perf.cpu_masks(args, self.h)
            evidence = perf.cpu_evidence(args, masks)
        self.assertEqual(masks, dict(owner=[0], peer=[0], client=[1]))
        self.assertEqual(evidence["logical_group_overlap"]["owner/peer"], [0])
        self.assertEqual(evidence["client_assignments"]["2"]["logical_cpus"], [1, 1])

    def test_strict_large_runner_default_placement_is_unchanged(self):
        args = SimpleNamespace(owner_cpus=None, peer_cpus=None, client_cpus=None,
                               clients=[1, 4], allow_cpu_sharing=False)
        with patch.object(perf.os, "sched_getaffinity", return_value=set(range(9))), \
             patch.object(perf, "physical_cpu_key", side_effect=str):
            self.assertEqual(perf.cpu_masks(args, self.h), dict(owner=[0, 1, 2, 3], peer=[4], client=[5, 6, 7, 8]))

    def test_client_selection_and_one_two_schedule(self):
        self.assertEqual(perf.client_counts("1,2"), [1, 2])
        self.assertEqual(perf.client_counts("4,1"), [1, 4])
        for raw in ("", "0", "3", "1,1", "a"):
            with self.subTest(raw=raw), self.assertRaises(argparse.ArgumentTypeError):
                perf.client_counts(raw)
        cells = perf.schedule(SimpleNamespace(seed=158, aa_blocks=2, ab_blocks=2, clients=[1, 2]))
        self.assertEqual(len(cells), 64)
        self.assertEqual({c["clients"] for c in cells}, {1, 2})
        for surface in ("standalone", "cluster"):
            for workload in ("get", "mixed50"):
                for count in (1, 2):
                    for stage in ("aa", "ab"):
                        starts = {c["arm"] for c in cells if c["position"] == 0 and
                                  (c["surface"], c["workload"], c["clients"], c["stage"]) == (surface, workload, count, stage)}
                        self.assertEqual(starts, {"A1", "A2"} if stage == "aa" else {"A", "B"})

    def test_cleanup_definitions_are_not_duplicated(self):
        tree = ast.parse((VALIDATION / "cluster_perf.py").read_text())
        self.assertEqual(sum(isinstance(node, ast.FunctionDef) and node.name == "stop_child" for node in tree.body), 1)
        reservation = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "Reservations")
        self.assertEqual(sum(isinstance(node, ast.FunctionDef) and node.name == "close" for node in reservation.body), 1)

    def capacity_helpers(self, count=3, reported=128, fail_open=None, fail_ping=None, fail_close=None):
        nodes = [dict(name=f"node-{i}", port=20000+i) for i in range(count)]
        state = dict(active={node["port"]: 0 for node in nodes}, attempts=Counter(), requests=[], closes=[])

        class Connection:
            def __init__(connection, port):
                connection.port = port
                connection.index = state["attempts"][port]
                connection.pings = 0
                state["attempts"][port] += 1
                if (port, connection.index) == fail_open:
                    raise ConnectionError("synthetic connect failure")
                state["active"][port] += 1

            def request(connection, *parts):
                state["requests"].append(dict(port=connection.port, index=connection.index,
                                               command=list(parts), active=dict(state["active"])))
                if parts == ("CONFIG", "GET", "maxclients"):
                    return ["*", [["$", b"maxclients".hex()], ["$", str(reported).encode().hex()]]]
                if parts == ("PING",):
                    connection.pings += 1
                    if (connection.port, connection.index, connection.pings) == fail_ping:
                        raise BrokenPipeError("synthetic send failure")
                    return ["+", "PONG"]
                raise AssertionError(parts)

            def close(connection):
                state["active"][connection.port] -= 1
                state["closes"].append((connection.port, connection.index))
                if (connection.port, connection.index) == fail_close:
                    raise OSError("synthetic close failure")

        h = SimpleNamespace(wire=SimpleNamespace(Connection=Connection),
                            topology=SimpleNamespace(bulk=lambda reply: bytes.fromhex(reply[1]).decode()
                                                     if reply[0] == "$" else None))
        return nodes, h, state

    def test_connection_capacity_observes_all_nodes_while_all_sockets_are_held(self):
        for count in (1, 3):
            with self.subTest(nodes=count):
                directory = self.root / f"capacity-{count}"
                directory.mkdir()
                nodes, h, state = self.capacity_helpers(count=count)
                with patch.object(perf, "utc_now", return_value="synthetic clock"):
                    report = perf.connection_capacity(SimpleNamespace(clients=[1, 4]), h, nodes, directory)
                self.assertTrue(report["complete"] and report["all_opened_connections_closed"])
                self.assertEqual(report["simultaneous_connections_per_node"], 5)
                self.assertEqual(len(state["closes"]), count * 5)
                self.assertEqual(state["active"], dict.fromkeys(state["active"], 0))
                self.assertTrue(all(set(request["active"].values()) == {5} for request in state["requests"]))
                for row in report["nodes"]:
                    self.assertEqual(len(row["requests"]), 11)
                    self.assertEqual(Counter(request["round"] for request in row["requests"] if "round" in request),
                                     {0: 5, 1: 5})
                    self.assertTrue(all(connection["closed"] for connection in row["connections"]))
                self.assertEqual(json.loads((directory / "connection-capacity.json").read_text()), report)

    def test_connection_capacity_rejects_observed_cpu_sized_limits(self):
        for reported in (1, 2):
            with self.subTest(reported=reported):
                directory = self.root / f"capacity-bad-{reported}"
                directory.mkdir()
                nodes, h, state = self.capacity_helpers(reported=reported)
                with patch.object(perf, "utc_now", return_value="synthetic clock"):
                    with self.assertRaisesRegex(RuntimeError, "must report CONFIG GET maxclients=128"):
                        perf.connection_capacity(SimpleNamespace(clients=[1, 4]), h, nodes, directory)
                report = json.loads((directory / "connection-capacity.json").read_text())
                self.assertFalse(report["complete"])
                self.assertTrue(report["all_opened_connections_closed"])
                self.assertEqual(report["nodes"][0]["requests"][0]["reply"][1][1],
                                 ["$", str(reported).encode().hex()])
                self.assertEqual(state["active"], dict.fromkeys(state["active"], 0))

    def test_connection_capacity_retains_failures_and_closes_surviving_connections(self):
        for fault, value, message in (("fail_open", (20001, 3), "synthetic connect failure"),
                                      ("fail_ping", (20001, 3, 2), "synthetic send failure"),
                                      ("fail_close", (20001, 3), "synthetic close failure")):
            with self.subTest(fault=fault):
                directory = self.root / fault
                directory.mkdir()
                nodes, h, state = self.capacity_helpers(**{fault: value})
                with patch.object(perf, "utc_now", return_value="synthetic clock"):
                    with self.assertRaisesRegex(OSError, message):
                        perf.connection_capacity(SimpleNamespace(clients=[1, 4]), h, nodes, directory)
                report = json.loads((directory / "connection-capacity.json").read_text())
                self.assertFalse(report["complete"])
                self.assertIn(message, report["failure"])
                self.assertEqual(report["all_opened_connections_closed"], fault != "fail_close")
                self.assertEqual(state["active"], dict.fromkeys(state["active"], 0))
                if fault == "fail_open":
                    failed = report["nodes"][1]["connections"][3]
                    self.assertFalse(failed["opened"])
                    self.assertIn(message, failed["open_error"])
                elif fault == "fail_ping":
                    failed = report["nodes"][1]["requests"][-1]
                    self.assertEqual((failed["connection"], failed["command"], failed["round"]), (3, ["PING"], 1))
                    self.assertIn(message, failed["error"])
                else:
                    self.assertIn(message, report["nodes"][1]["connections"][3]["close_error"])

    def test_fixture_checks_capacity_for_all_arms_before_yield(self):
        import binascii
        slot = binascii.crc_hqx(b"f-bench", 0) & 16383

        class Reservations:
            def __init__(self, count, _used):
                self.ports = list(range(20000, 20000+count))

            def release(self, _index):
                pass

            def close(self):
                pass

        for arm in ("A1", "A2", "A", "B"):
            for surface in ("standalone", "cluster"):
                with self.subTest(arm=arm, surface=surface):
                    count = 3 if surface == "cluster" else 1
                    _, h, state = self.capacity_helpers(count=count)
                    owner_index = next(i for i, (low, high) in enumerate(perf.RANGES) if low <= slot <= high) if count == 3 else 0
                    owner_port = 20000 + owner_index

                    def request(port, *parts):
                        if parts == ("PING",):
                            return ["+", "PONG"]
                        if parts == ("CLUSTER", "MYID"):
                            return ["$", f"{port:040x}".encode().hex()]
                        if parts[:2] == ("CLUSTER", "KEYSLOT"):
                            return [":", str(slot)]
                        if parts[0] == "CLUSTER":
                            return ["+", "OK"]
                        if parts[0] == "SET":
                            return ["+", "OK"] if port == owner_port else ["-", f"MOVED {slot} 127.0.0.1:{owner_port}"]
                        if parts[0] == "GET":
                            return ["$", b"value".hex()]
                        if parts[0] == "DEL":
                            return [":", "1"]
                        raise AssertionError(parts)

                    h.topology.request = request
                    h.topology.wait_for = lambda test, _timeout: test()
                    args = SimpleNamespace(clients=[1, 4], node_timeout_ms=5000, startup_timeout=1, settle_ms=0)
                    masks = dict(owner=[0, 1, 2, 3], peer=[4])
                    directory = self.root / f"{arm}-{surface}"
                    directory.mkdir()
                    with patch.object(perf, "Reservations", Reservations), \
                         patch.object(perf.subprocess, "Popen", return_value=SimpleNamespace(pid=99, poll=lambda: None)), \
                         patch.object(perf, "stop_child"), patch.object(perf.time, "sleep"), \
                         patch.object(perf, "cluster_snapshot", return_value=[]), patch.object(perf, "snapshot_ok", return_value=True), \
                         patch.object(perf, "utc_now", return_value="synthetic clock"):
                        with perf.fixture(args, h, Path("synthetic-server-"+arm), surface, masks, directory, set()) as (nodes, *_):
                            self.assertEqual(len(nodes), count)
                            self.assertTrue(all(node["command"][2] == "128" and node["connection_limit"] == 128 for node in nodes))
                            report = json.loads((directory / "connection-capacity.json").read_text())
                            self.assertTrue(report["complete"] and report["all_opened_connections_closed"])
                            self.assertEqual(state["active"], dict.fromkeys(state["active"], 0))
                            self.assertEqual(len(state["closes"]), count * 5)

    def aa_rows(self):
        args = SimpleNamespace(aa_blocks=2, ab_blocks=4, seed=158, clients=[1, 4])
        rows = [dict(cell, commands_per_second=100.0, cpu_ns_per_command=100.0, p99_us=100.0)
                for cell in perf.schedule(args) if cell["stage"] == "aa"]
        return args, rows

    def test_aa_gate_accepts_exact_bounds_and_uses_paired_medians(self):
        args, rows = self.aa_rows()
        self.assertTrue(perf.assess_aa(rows, args)["passed"])
        for row in rows:
            if row["arm"] == "A2":
                row.update(commands_per_second=105.0, cpu_ns_per_command=95.0, p99_us=115.0)
        result = perf.assess_aa(rows, args)
        self.assertTrue(result["passed"])
        self.assertEqual(result["cases"][0]["gates"]["commands_per_second"]["median_paired_ratio"], 1.05)

    def test_aa_gate_rejects_missing_zero_nonfinite_and_outside_bounds(self):
        args, original = self.aa_rows()
        self.assertFalse(perf.assess_aa(original[:-1], args)["passed"])
        for value in (0, -1, float("inf"), float("nan"), None):
            with self.subTest(value=value):
                rows = copy.deepcopy(original)
                rows[0]["p99_us"] = value
                self.assertFalse(perf.assess_aa(rows, args)["passed"])
        for metric, value in (("commands_per_second", 106), ("cpu_ns_per_command", 94), ("p99_us", 116)):
            with self.subTest(metric=metric):
                rows = copy.deepcopy(original)
                for row in rows:
                    if row["arm"] == "A2":
                        row[metric] = value
                self.assertFalse(perf.assess_aa(rows, args)["passed"])

    def test_aa_gate_rejects_duplicate_and_already_started_ab_rows(self):
        args, rows = self.aa_rows()
        self.assertFalse(perf.assess_aa(rows + [rows[0]], args)["passed"])
        self.assertFalse(perf.assess_aa(rows + [dict(rows[0], stage="ab")], args)["passed"])

    def test_main_stops_before_any_ab_fixture_when_aa_gate_fails(self):
        path, manifest = self.build()
        path.write_text(json.dumps(manifest))
        wire_binary, wire_path, _ = self.wire()
        repository = self.root / "repo"
        repository.mkdir()
        output = self.root / "measurement"
        argv = ["cluster_perf.py", "--repo", str(repository), "--baseline", manifest["server"]["path"],
                "--candidate", manifest["server"]["path"], "--baseline-receipt", str(path), "--candidate-receipt", str(path),
                "--wire-driver", str(wire_binary), "--wire-receipt", str(wire_path), "--heavy-lock", str(self.root / "lock"),
                "--outdir", str(output), "--clock-source", "ci-runner", "--clock-utc", "2026-12-11T12:00:00Z"]
        observed = []
        def cell_result(_args, _h, _identities, _masks, _ports, cell):
            observed.append(cell.copy())
            return dict(cell, commands_per_second=110.0 if cell["arm"] == "A2" else 100.0,
                        p99_us=100.0, cpu_ns_per_command=100.0, owner_cpu_ns_per_command=100.0,
                        rss_kib=1000, pss_kib=900, batches=1000, reportable=True)
        masks = dict(owner=[0], peer=[1], client=[2, 3, 4, 5])
        with patch.object(sys, "argv", argv), patch.object(perf, "helpers", return_value=self.h), \
             patch.object(perf, "exclusive_lock", return_value=nullcontext({"synthetic": True})), \
             patch.object(perf, "cpu_masks", return_value=masks), patch.object(perf, "cpu_evidence", return_value={}), \
             patch.object(perf.os, "sched_getaffinity", return_value=set(range(6))), \
             patch.object(perf.os, "sched_setaffinity"), patch.object(perf.signal, "signal"), \
             patch.object(perf.signal, "setitimer"), patch.object(perf, "run_cell", side_effect=cell_result), \
             redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(RuntimeError, "no A/B cell was started"):
                perf.main()
        self.assertEqual(len(observed), 32)
        self.assertEqual({cell["stage"] for cell in observed}, {"aa"})
        metadata = json.loads((output / "metadata.json").read_text())
        self.assertEqual(metadata["aa_gate"]["state"], "failed")
        self.assertEqual(metadata["clock"]["source"], "ci-runner")
        self.assertEqual(metadata["clock"]["anchor_input"], "2026-12-11T12:00:00Z")
        self.assertFalse(metadata["complete"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--real-b-manifest", type=Path)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    REPO = args.repo.resolve(strict=True)
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(ReceiptChecks)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    report = dict(scope="Static Python receipt validation with synthetic byte files; no compiler, server or wire client executed",
                  tests_run=result.testsRun, failures=len(result.failures), errors=len(result.errors),
                  successful=result.wasSuccessful())
    if result.wasSuccessful() and args.real_b_manifest:
        h = perf.helpers(REPO)
        raw = json.loads(args.real_b_manifest.read_bytes())
        actual = receipts.identify(Path(raw["server"]["path"]), args.real_b_manifest, h)
        report["actual_b_receipt"] = dict(path=str(args.real_b_manifest), sha256=actual["receipt_sha256"],
            server_sha256=actual["sha256"], verified_dependency_files=len(actual["verified_dependency_files"]),
            compared_dependency_files=len(actual["contract"]["frozen_dependency_sha256"]),
            contract=actual["contract"], wire_binding=actual["wire_driver_sha256"])
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    raise SystemExit(0 if report["successful"] else 1)
