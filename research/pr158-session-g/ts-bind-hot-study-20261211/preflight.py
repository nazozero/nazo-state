#!/usr/bin/env python3
"""Pure runtime/schema/source preparation checks: no Cargo, service or workload."""
import argparse
import ast
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import traceback
from types import SimpleNamespace
from unittest.mock import patch

import common
from common import (BASE, CANDIDATE, HERE, MEASUREMENT, comparison, contract, digest,
                    git, load, metrics, require, utc, write)
import measurement_preflight as original
from build import actual_compiler
from observe import untimed_exchange, untimed_helper, wal_receipt


def check_source_proof(repo):
    proof = load(HERE / "source-bound-proof.json")
    require((proof["baseline"], proof["candidate"]) == (BASE, CANDIDATE), "source proof pair mismatch")
    for arm in (BASE, CANDIDATE):
        for path, expected in proof["files"].items():
            raw = git(repo, "show", arm + ":" + path, raw=True)
            blob = hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()
            require(blob == expected["git_blob"] and len(raw) == expected["bytes"]
                    and hashlib.sha256(raw).hexdigest() == expected["sha256"], "source proof drift: " + path)
    x = proof["kv_shape"]
    put = 20 + 1 + 1 + 1 + x["key_bytes"] + 1 + x["value_bytes"] + 1 + 1
    require(put == x["single_put_bytes"] == 62 and x["batch_put_bytes"] == 2 * put == 124, "ordinary Postcard frame derivation")
    require(8 + 27 + put + 3 * (2 * put) == x["setup_plus_missing_delete_and_three_wire_batches_max_bytes"] == 469,
            "wire controls must fit source setup proof")
    return dict(exact_files=len(proof["files"]), both_source_arms_verified=True,
                original_driver_sha256=proof["driver_sha256"], not_observation_fitted=True)


def self_check(cfg):
    assertions = 0
    def check(value, message):
        nonlocal assertions
        assertions += 1
        require(value, message)
    def rejects(action, message):
        nonlocal assertions
        try:
            action()
        except (AssertionError, KeyError, ValueError):
            assertions += 1
        else:
            raise AssertionError(message)
    original.self_check(cfg, load(HERE / "cold-contract.proposal-v1.json"))
    assertions += original.CHECKS
    for path in HERE.glob("*.py"):
        ast.parse(path.read_text(), filename=str(path))
        check(True, "all Python parses")
    for cell in cfg["measurement"]["cells_in_order"]:
        names = cfg["measurement"]["gate_metrics_by_surface"][cell["surface"]]
        rows = [dict(pair=i, role=r, valid_observation=True, metrics={m: 100 for m in names})
                for i in range(6) for r in ("candidate", "control")]
        good = comparison(rows, cell, "aa", cfg["measurement"])
        check(good["aa_stable"] and not good["adopt"], "identity AA stable, not accepted product")
        missing = comparison(rows[:-1], cell, "aa", cfg["measurement"])
        check(not missing["aa_stable"] and any(missing["unknown"].values()), "incomplete pair stays unknown")
        for special in (0, -1, None, float("nan"), float("inf")):
            bad = copy.deepcopy(rows); bad[0]["metrics"][names[0]] = special
            value = comparison(bad, cell, "aa", cfg["measurement"])
            check(value["medians"][names[0]] is None and not value["aa_stable"], "invalid metric cannot pass AA")
        transferred = copy.deepcopy(rows)
        cpu = next(x for x in names if "cpu_ns" in x)
        for row in transferred:
            if row["role"] == "candidate": row["metrics"][cpu] = 120
        value = comparison(transferred, cell, "ab", cfg["measurement"])
        check(cpu in value["adverse"] and value["conclusion"] == "valid_adverse", "adverse result preserved")
        rejects(lambda: comparison(rows + [rows[0]], cell, "ab", cfg["measurement"]), "duplicate identity accepted")
    a = {"processes": {"embedded": dict(pid=1, cpu_ns=100, rss_kib=7, pss_kib=5)}}
    b = {"processes": {"embedded": dict(pid=1, cpu_ns=300, rss_kib=9, pss_kib=6)}}
    value = metrics("commands", a, b, 10, 100, 1)
    check(value["cpu_ns_per_command"] == 20 and not any("client" in x for x in value), "one embedded process only")
    aa = {"processes": {role: dict(pid=i, cpu_ns=100, rss_kib=100, pss_kib=50)
                        for i, role in enumerate(("coordinator", "peer", "client"), 1)}}
    bb = copy.deepcopy(aa)
    for role in bb["processes"]: bb["processes"][role]["cpu_ns"] += 100
    v = metrics("tcp-two-nodes", aa, bb, 10, 100, 1)
    check(v["service_cpu_ns_per_op"] == 20 and v["total_cpu_ns_per_op"] == 30
          and v["total_pss_kib"] == 150 and len(v) == 17, "complete 17-role/sum metrics")
    bad = copy.deepcopy(bb); bad["processes"]["client"]["pid"] = 42
    rejects(lambda: metrics("tcp-two-nodes", aa, bad, 10, 100, 1), "PID replacement accepted")
    with tempfile.TemporaryDirectory(prefix="g-hot-pure-preflight-") as temporary:
        p = Path(temporary)
        compiler_checks(p / "compiler", check, rejects)
        cleanup_checks(p / "cleanup", check, rejects)
        evidence_checks(p / "evidence", check, rejects)
    return assertions


def compiler_checks(root, check, rejects):
    """Tiny inert files only; exercise source/Cargo/rustc output binding, no rustc."""
    for role, cargo_name, relative_source, relative_manifest, kind in (
        ("core", "nazo_state", "src/lib.rs", "Cargo.toml", "lib"),
        ("service-library", "nazo_state_server", "crates/nazo-state-server/src/lib.rs", "crates/nazo-state-server/Cargo.toml", "lib"),
        ("server", "nazo-state-server", "crates/nazo-state-server/src/main.rs", "crates/nazo-state-server/Cargo.toml", "bin"),
    ):
        folder = root / role
        source_root, target_root, receipts = folder / "source", folder / "target", folder / "receipts"
        source = source_root / relative_source
        source.parent.mkdir(parents=True)
        source.write_text("// synthetic, never compiled\n")
        manifest = source_root / relative_manifest
        manifest.write_text("# synthetic, never passed to Cargo\n")
        receipts.mkdir()
        output_dir = target_root / "release" / "build" / "synthetic" / "out"
        output_dir.mkdir(parents=True)
        name = cargo_name.replace("-", "_")
        emitted = output_dir / (("lib" if kind == "lib" else "") + name + "-a1" + (".rlib" if kind == "lib" else ""))
        emitted.write_bytes(b"inert synthetic output, never executed\n")
        cargo_output = emitted if kind == "lib" else target_root / "release" / cargo_name
        cargo_output.write_bytes(emitted.read_bytes())
        # Both a workspace cwd and a crate cwd resolve to the same exact source.
        cwd = source_root if role == "core" else manifest.parent
        artifact = dict(target=dict(name=cargo_name, src_path=str(source), kind=[kind]),
                        manifest_path=str(manifest), filenames=[str(cargo_output)],
                        executable=str(cargo_output) if kind == "bin" else None,
                        profile=dict(opt_level="3", debuginfo=1, debug_assertions=False, test=False))
        invocation = dict(cwd=str(cwd), environment={"CARGO_TARGET_DIR": str(target_root)},
                          argv=["/synthetic/rustc", "--crate-name", name, str(source.relative_to(cwd)),
                                "-C", "opt-level=3", "-C", "lto=thin", "-C", "codegen-units=1", "-C", "debuginfo=1",
                                "-C", "extra-filename=-a1", "--out-dir", str(output_dir), "--cfg", 'feature="timeseries"'])
        receipt = receipts / "invocation.json"

        def parse(value=None, item=None):
            write(receipt, invocation if value is None else value)
            return actual_compiler(receipts, artifact if item is None else item, "/synthetic/rustc", ["timeseries"],
                linked=kind == "bin", source_root=source_root, target_root=target_root, role=role)

        value = parse()
        proof = value["source_binding"]["output"]
        check(proof["actual_body"] == proof["cargo_body"] == digest(emitted), "actual emitted and Cargo published bodies bound")
        check(proof["same_inode"] == (kind == "lib") and value["resolved_source"] == str(source), "exact source and published output mapping")
        for flag in ("opt-level=2", "codegen-units=128", "debuginfo=0", "debug-assertions=on") + (("lto=off",) if kind == "bin" else ()):
            changed = copy.deepcopy(invocation); changed["argv"] += ["-C", flag]
            rejects(lambda: parse(changed), "last compiler override accepted")
        changed = copy.deepcopy(invocation); changed["argv"] += ["-Copt-level=0"]
        rejects(lambda: parse(changed), "compact last compiler override accepted")
        changed = copy.deepcopy(invocation); changed["argv"][3] = str(source); changed["cwd"] = str(folder / "outside")
        rejects(lambda: parse(changed), "outside cwd accepted even with absolute source")
        changed = copy.deepcopy(invocation); changed["environment"]["CARGO_TARGET_DIR"] = str(folder / "other-target")
        rejects(lambda: parse(changed), "foreign actual target environment accepted")
        changed = copy.deepcopy(invocation); changed["argv"][changed["argv"].index("--out-dir") + 1] = str(folder / "outside-target")
        rejects(lambda: parse(changed), "escaped rustc output accepted")
        changed = copy.deepcopy(invocation); changed["argv"] += ["--out-dir", str(output_dir)]
        rejects(lambda: parse(changed), "duplicate actual output path accepted")
        changed = copy.deepcopy(invocation); changed["argv"] += ["-o", str(cargo_output)]
        rejects(lambda: parse(changed), "undeclared direct output override accepted")
        changed = copy.deepcopy(artifact); changed["manifest_path"] = str(source_root / "wrong-Cargo.toml")
        rejects(lambda: parse(item=changed), "foreign Cargo manifest accepted")
        changed = copy.deepcopy(artifact); changed["target"]["src_path"] = str(source_root / "wrong.rs")
        rejects(lambda: parse(item=changed), "foreign Cargo source accepted")
        changed = copy.deepcopy(artifact); changed["target"]["name"] = "foreign"
        rejects(lambda: parse(item=changed), "foreign Cargo target accepted")
        changed = copy.deepcopy(artifact); changed["filenames"] = [str(folder / "outside-output.rlib")]
        if kind == "bin": changed["executable"] = changed["filenames"][0]
        rejects(lambda: parse(item=changed), "Cargo published output escaped target")
        if kind == "bin":
            cargo_output.write_bytes(b"changed inert body\n")
            rejects(parse, "different published ELF body accepted")


def cleanup_checks(root, check, rejects):
    """Mock process handles only: no child or service is launched."""
    nodes = [n for n in ast.walk(ast.parse((HERE / "build.py").read_text()))
             if isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id == "command"]
    check(len(nodes) == 5 and all(any(k.arg == "own_group" and isinstance(k.value, ast.Constant)
          and k.value.value is False for k in n.keywords) for n in nodes), "all internal build commands inherit the controlled stage group")

    class Child:
        pid = 987654
        def __init__(self, timeout=False):
            self.timeout = timeout; self.returncode = 0; self.killed = False
        def wait(self, timeout):
            if self.timeout:
                self.timeout = False
                raise subprocess.TimeoutExpired("synthetic", timeout)
            return self.returncode
        def poll(self):
            return self.returncode
        def kill(self):
            self.killed = True; self.returncode = -9

    for own_group in (True, False):
        child = Child()
        with patch.object(common.subprocess, "Popen", return_value=child) as start, \
             patch.object(common.os, "killpg") as kill, \
             patch.object(common.os, "getpid", return_value=1234), \
             patch.object(common.os, "getpgrp", return_value=1234):
            common.command(["inert-mocked-child"], root, {}, root / str(own_group), 5, own_group=own_group)
        check(start.call_args.kwargs["start_new_session"] is own_group, "only outer controller detaches a process group")
        check(kill.call_count == int(own_group), "outer cleanup also kills descendants after leader has exited")
    child = Child(timeout=True)
    with patch.object(common.subprocess, "Popen", return_value=child), \
         patch.object(common.os, "killpg") as kill, \
         patch.object(common.os, "getpid", return_value=1234), \
         patch.object(common.os, "getpgrp", return_value=1234):
        try:
            common.command(["inert-mocked-child"], root, {}, root / "inner-timeout", 5, own_group=False)
        except subprocess.TimeoutExpired:
            check(child.killed and kill.call_count == 0, "inner timeout reaps direct child and propagates for outer group cleanup")
        else:
            raise AssertionError("inner timeout swallowed")
    check(load(root / "inner-timeout" / "completion.json")["timed_out"] is True,
          "original inner timeout completion preserved")


def evidence_checks(root, check, rejects):
    """Synthetic response prefixes and tiny WAL bodies; no network or persistence engine."""
    root.mkdir(parents=True)

    def argv_wire(args):
        args = [x if isinstance(x, bytes) else str(x).encode() for x in args]
        return b"*%d\r\n" % len(args) + b"".join(b"$%d\r\n" % len(x) + x + b"\r\n" for x in args)

    class Client:
        def __init__(self, responses):
            self.reader = SimpleNamespace(data=bytearray()); self.responses = list(responses)
        def request(self, *args):
            raw, reply, error = self.responses.pop(0)
            self.reader.data.extend(raw)
            if error: raise error
            return reply

    def capture(client, query):
        client.reader.data.clear()
        reply = client.request(*query)
        return reply, bytes(client.reader.data)

    ctx = SimpleNamespace(ts=SimpleNamespace(argv_wire=argv_wire, capture=capture))
    client = Client([(b"-ERR synthetic\r\n", ["-", "ERR synthetic"], None)])
    reply, _ = untimed_exchange(ctx, client, ["DUMP", "g:key"], root / "error-reply")
    rejects(lambda: require(reply[0] not in ("-", "!"), "caller semantic error"), "error reply accepted")
    check((root / "error-reply.response.bin").read_bytes() == b"-ERR synthetic\r\n"
          and load(root / "error-reply.capture.json")["response_parse_complete"], "semantic error retained after complete raw reply")
    client = Client([(b"$9\r\npart", None, EOFError("synthetic truncated reply"))])
    try:
        untimed_exchange(ctx, client, ["DUMP", "g:key"], root / "partial-reply")
    except EOFError:
        check((root / "partial-reply.response.bin").read_bytes() == b"$9\r\npart"
              and not load(root / "partial-reply.capture.json")["response_parse_complete"], "transport failure retains exact actual prefix")
    else:
        raise AssertionError("partial transport error swallowed")
    client = Client([(b"*0\r\n", ["*", []], None)])
    def bit_failure():
        client.request("TS.RANGE", "g:key", "-", "+")
        raise AssertionError("synthetic exact-bit mismatch")
    rejects(lambda: untimed_helper(ctx, client, root / "helper-bit-failure", bit_failure), "helper bit error swallowed")
    info = load(root / "helper-bit-failure.capture.json")
    check(not info["helper_complete"] and info["requests"][0]["response_parse_complete"]
          and (root / "helper-bit-failure.response.bin").read_bytes() == b"*0\r\n"
          and "request" not in vars(client), "helper semantic failure preserves actual sequence and restores class method")
    client = Client([(b"+OK\r\n", ["+", "OK"], None), (b"$4\r\nx", None, EOFError("synthetic helper EOF"))])
    old = client.request; client.request = old
    def helper_transport_failure():
        client.request("TS.RANGE", "g:key", "-", "+")
        client.request("DUMP", "g:key")
    try:
        untimed_helper(ctx, client, root / "helper-partial", helper_transport_failure)
    except EOFError:
        info = load(root / "helper-partial.capture.json")
        check(not info["helper_complete"] and info["requests"][0]["response_parse_complete"]
              and not info["requests"][1]["response_parse_complete"]
              and (root / "helper-partial.response.bin").read_bytes() == b"+OK\r\n$4\r\nx"
              and client.request is old, "helper EOF preserves both full reply and prefix and restores prior override")
    else:
        raise AssertionError("helper EOF swallowed")
    storage = root / "state"; storage.mkdir()
    wal = storage / "state.wal"
    wal_receipt(storage, "memory", 100, receipt_path=root / "memory.json")
    check(load(root / "memory.json")["validation_passed"], "absent Memory WAL recorded immediately")
    wal.write_bytes(b"NZSTATE1synthetic")
    before = wal_receipt(storage, "write", 100, receipt_path=root / "before.json")
    wal.write_bytes(b"NZSTATE1later")
    check(load(root / "before.json")["sha256"] == before["sha256"] != digest(wal)["sha256"], "before-reopen receipt survives later body change")
    wal.write_bytes(b"BADMAGICsynthetic")
    rejects(lambda: wal_receipt(storage, "write", 100, receipt_path=root / "bad-magic.json"), "bad WAL magic accepted")
    check(load(root / "bad-magic.json")["sha256"] == digest(wal)["sha256"]
          and not load(root / "bad-magic.json")["validation_passed"], "invalid original WAL body receipt retained")
    wal.write_bytes(b"NZSTATE1synthetic")
    rejects(lambda: wal_receipt(storage, "sync", 8, receipt_path=root / "over-budget.json"), "over-budget WAL accepted")
    rejects(lambda: wal_receipt(storage, "sync", 100, 8, 0, 1, receipt_path=root / "over-source-bound.json"), "source-bound violation accepted")
    check(load(root / "over-budget.json")["bytes"] == load(root / "over-source-bound.json")["bytes"] == wal.stat().st_size,
          "both original rejected WAL sizes saved before assertions")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    require(not args.output.exists(), "preserve first preflight outcome")
    result = dict(schema="pr158.g.ts-hot.runtime-preflight.v1", started_at=utc(), executed_product=False,
                  measured=False, execution_authorized=False)
    try:
        cfg = contract()
        result["pure_assertions"] = self_check(cfg)
        if args.repo:
            result["source_preflight"] = original.verify_sources(cfg, args.repo)
            result["new_source_bound_proof"] = check_source_proof(args.repo)
        result["passed"] = True
    except BaseException as error:
        result.update(passed=False, error=repr(error), traceback=traceback.format_exc())
    result.update(finished_at=utc(), preparation_affinity=sorted(os.sched_getaffinity(0)),
                  preflight_sha256=digest(Path(__file__))["sha256"])
    write(args.output, result)
    print(json.dumps({k: result[k] for k in ("passed", "pure_assertions", "error") if k in result}))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
