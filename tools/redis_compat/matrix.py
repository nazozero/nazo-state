#!/usr/bin/env python3
"""Regenerate the inventory and scoped wire comparisons using disposable local servers."""
from server_cases import help_shape
import argparse
from contextlib import contextmanager, ExitStack
import hashlib
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from wire import Connection, equivalent

VERSION = "8.12.0"
PROFILE_MODULES = ("redisbloom", "redisearch", "rejson", "redistimeseries")
COMPATIBILITY_SCOPE = json.loads(Path(__file__).with_name("compatibility_scope.json").read_text())


def unsupported_scope(name):
    """Match only a declared family and its descendants, not sibling commands."""
    name = name.lower()
    for scope, boundary in COMPATIBILITY_SCOPE.items():
        if not isinstance(boundary, dict):
            continue
        if any(name == family or name.startswith(family + "|")
               for family in boundary.get("commands", ())):
            return scope
    return None


def unsupported_command(name):
    """Keep reference catalog entries, but never count excluded APIs as compatible."""
    return unsupported_scope(name) is not None


def unsupported_request(request):
    return unsupported_command("|".join(str(word) for word in request[:2]))


@contextmanager
def running(command, directory, port=None):
    log_path = directory / "server.log"
    with log_path.open("w+b") as log:
        proc = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE, stderr=log)
        try:
            if port is None:
                line = proc.stdout.readline()
                if not line:
                    raise RuntimeError(log_path.read_text())
                port = int(line.decode().strip().rsplit(":", 1)[1])
            for _ in range(400):
                if proc.poll() is not None:
                    raise RuntimeError(log_path.read_text())
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.1):
                        break
                except OSError:
                    time.sleep(.02)
            else:
                raise RuntimeError(f"server did not start on port {port}")
            yield port
        finally:
            if proc.poll() is None:
                proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            proc.stdout.close()


@contextmanager
def reference(args, profile):
    with tempfile.TemporaryDirectory() as tmp, socket.socket() as reservation:
        directory = Path(tmp)
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
        reservation.close()
        cmd = [args.redis_server]
        if profile == "sentinel":
            conf = directory / "sentinel.conf"
            conf.touch()
            cmd.extend([conf, "--sentinel"])
        cmd += ["--bind", "127.0.0.1", "--port", str(port), "--save", "", "--logfile", str(directory / "server.log")]
        if profile == "cluster":
            # The cluster bus also only listens on loopback in this isolated instance.
            with socket.socket() as bus:
                bus.bind(("127.0.0.1", 0))
                bus_port = bus.getsockname()[1]
            cmd += ["--cluster-enabled", "yes", "--cluster-port", str(bus_port),
                    "--cluster-bus-port-protected-mode", "no"]
        if profile == "distribution":
            for name in PROFILE_MODULES:
                cmd.extend(["--loadmodule", args.modules / f"{name}.so"])
        with running(cmd, directory, port) as ready:
            yield ready


def redis_json(args, port, *command):
    data = subprocess.check_output([args.redis_cli, "-3", "--json", "-p", str(port), *command])
    return json.loads(data)


def compact(node):
    if isinstance(node, list):
        return [compact(v) for v in node]
    if isinstance(node, dict):
        return {k: compact(v) for k, v in node.items()
                if k not in ("summary", "description", "display_text", "history", "since", "complexity", "notes")}
    return node


def catalog(args, port):
    docs = redis_json(args, port, "COMMAND", "DOCS")
    names = {}
    def visit(info, entry):
        name = info[0].lower()
        names[name] = {
            "family": entry.get("module", entry["group"]),
            "group": entry["group"], "arity": info[1], "flags": sorted(info[2]),
            "key_specs": compact(info[8]), "arguments": compact(entry.get("arguments", [])),
        }
        children = {k.lower(): v for k, v in entry.get("subcommands", {}).items()}
        for child in info[9]:
            visit(child, children[child[0].lower()])
    docs = {k.lower(): v for k, v in docs.items()}
    for info in redis_json(args, port, "COMMAND"):
        visit(info, docs[info[0].lower()])
    return names


def schemas(root):
    result = {}
    for path in (root / "src" / "commands").glob("*.json"):
        for name, entry in json.loads(path.read_bytes()).items():
            if "reply_schema" in entry:
                name = "|".join([entry["container"], name]) if "container" in entry else name
                result[name.lower()] = compact(entry["reply_schema"])
    return result


def put_jsonl(path, rows):
    with path.open("w", encoding="utf8") as f:
        for row in rows:
            f.write(json.dumps(row, ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n")


def settle_reference_index(connection, request, reply):
    """Wait for Redis's documented asynchronous initial/rebuild scan.

    FT.CREATE and FT.SYNUPDATE acknowledge before that scan finishes. Compare
    later data observations after FT.INFO says indexing=0, without changing
    either reply or imposing a delay on ordinary writes.
    """
    if str(request[0]).upper() not in ("FT.CREATE", "FT.SYNUPDATE") or reply != ["+", "OK"]:
        return None
    started = time.monotonic()
    last = None
    while time.monotonic() - started < 30:
        last = connection.request("FT.INFO", request[1])
        if last[0] == "%":
            fields = last[1]
        elif last[0] == "*":
            fields = list(zip(last[1][::2], last[1][1::2]))
        else:
            raise AssertionError(("FT.INFO after acknowledged index update", last))
        indexing = next((value for key, value in fields
                         if key in (["$", b"indexing".hex()], ["+", "indexing"])), None)
        if indexing == [":", "0"]:
            return {"condition": "reference FT.INFO indexing == 0",
                    "index": str(request[1]), "wait_seconds": time.monotonic() - started}
        time.sleep(.01)
    raise TimeoutError(("reference index scan did not complete", request[1], last))


def coverage_rows(inventory, observations, flows):
    """Keep exact wire comparisons, error probes and integration evidence apart."""
    rows = []
    for name, item in sorted(inventory.items()):
        cases = [x for x in observations if x["command"] == name]
        arity = [x for x in cases if x["case"] == "insufficient arguments"]
        behavior = [x for x in cases if x["case"] != "insufficient arguments"]
        diagnostics = [x for x in behavior if x.get("scope") == "diagnostic schema"]
        passed_flows = [flow for flow in flows if flow["passed"] and name in flow["successful_commands"]]
        error_flows = [flow for flow in flows if flow["passed"] and name in flow["commands"]
                       and name not in flow["successful_commands"]]
        differences = sum(not x["equal"] for x in cases)
        successful = [x for x in behavior if x.get("scope") != "diagnostic schema" and x["equal"] and x["reference"][0] not in
                      ("-", "transport-error", "mode-unavailable") and x["reference"] != ["+", "QUEUED"]]
        exclusion = unsupported_scope(name)
        excluded = exclusion is not None
        status = ("explicitly unsupported" if excluded else
                  "observed difference" if differences else
                  "matched exercised scenarios" if successful else
                  "passed scoped integration flow" if passed_flows else
                  "passed scoped error flow only" if error_flows else
                  "matched diagnostic schemas only" if diagnostics else
                  "matched error scenarios only" if behavior else
                  "arity observation only" if arity else "unverified")
        rows.append({"command": name, "family": item["family"], "profiles": item["profiles"],
                     "arity_observations": len(arity), "behavior_observations": len(behavior),
                     "matched_behavior_observations": 0 if excluded else sum(x["equal"] for x in behavior),
                     "successful_behavior_observations": 0 if excluded else len(successful),
                     "diagnostic_schema_observations": len(diagnostics),
                     "differences": differences, "observation_status": status,
                     "integration_flows": [] if excluded else [flow["name"] for flow in passed_flows],
                     "integration_error_flows": [] if excluded else [flow["name"] for flow in error_flows],
                     "integration_scope": "flow assertions; raw replies retained separately" if passed_flows and not excluded else None,
                     "unavailable_candidate_modes": sorted({x["profile"] for x in cases
                         if x["candidate"][0] == "mode-unavailable"}),
                     "full_command_semantics": "unsupported" if excluded else "unverified",
                     "scope_exclusion": exclusion})
    return rows


def collect(args):
    inventory, observations, module_versions, mode_results = {}, [], {}, {}
    args.output.mkdir(parents=True, exist_ok=True)
    def digest(path):
        with Path(path).open("rb") as file:
            return hashlib.file_digest(file, "sha256").hexdigest()
    candidate_digest = digest(args.nazo)
    candidate_dir = args.output / "candidate"
    candidate_dir.mkdir(exist_ok=True)
    reply_schemas = schemas(args.redis_source)
    setup = {"bare": "bare executable", "distribution": "release configuration modules",
             "cluster": "cluster enabled, unassigned slots", "sentinel": "sentinel mode"}
    with running([args.nazo, "127.0.0.1:0", "16"], candidate_dir) as nazo:
        for profile in setup:
            candidate_profile = profile if profile in ("cluster", "sentinel") else "standalone"
            cluster_directory = args.output / ("candidate-" + candidate_profile)
            cluster_directory.mkdir(exist_ok=True)
            command = [args.nazo, "127.0.0.1:0", "16"]
            if profile == "cluster":
                with socket.socket() as bus:
                    bus.bind(("127.0.0.1", 0))
                    bus_port = bus.getsockname()[1]
                command += ["--cluster-enabled", "yes", "--cluster-port", str(bus_port),
                            "--cluster-bus-port-protected-mode", "no",
                            "--cluster-config-file", str(cluster_directory / "nodes.conf")]
            elif profile == "sentinel":
                command += ["--sentinel"]
            with reference(args, profile) as redis, ExitStack() as stack:
                candidate_port = nazo
                if profile in ("cluster", "sentinel"):
                    try:
                        candidate_port = stack.enter_context(running(command, cluster_directory))
                        mode_results[profile] = {"started": True}
                    except RuntimeError as error:
                        candidate_port = None
                        mode_results[profile] = {"started": False, "error": str(error)}
                info = subprocess.check_output([args.redis_cli, "--raw", "-p", str(redis), "INFO", "SERVER"]).decode()
                if f"redis_version:{VERSION}\r\n" not in info:
                    raise ValueError("reference version mismatch")
                commands = catalog(args, redis)
                if profile != "sentinel":
                    module_versions[profile] = {m["name"]: m["ver"] for m in redis_json(args, redis, "MODULE", "LIST")}
                for name, item in commands.items():
                    row = inventory.setdefault(name, {"name": name, **item, "profiles": [],
                        "behavior": "unsupported" if unsupported_command(name) else "unverified"})
                    row["profiles"].append(profile)
                    if name in reply_schemas:
                        row["reference_reply_schema"] = reply_schemas[name]
                    elif "reference_reply_schema" not in row:
                        row["reference_reply_schema"] = None
                for version in (2, 3):
                    a = Connection(redis, version)
                    b = Connection(candidate_port, version) if candidate_port is not None else None
                    queued = []
                    try:
                        def probe(label, request):
                            nonlocal a,b,queued
                            values=[];bounds=[];reset=False
                            for endpoint in (a,b):
                                if endpoint is None:
                                    values.append(["mode-unavailable", candidate_profile])
                                    bounds.append((0, 0))
                                    continue
                                started = time.time_ns()
                                try:
                                    values.append(endpoint.request(*request))
                                except (OSError, EOFError, ValueError) as error:
                                    values.append(["transport-error",type(error).__name__,str(error)])
                                    reset=True
                                bounds.append((started, time.time_ns()))
                            left,right=values
                            cmd=str(request[0]).lower()
                            sub=(cmd+"|"+str(request[1]).lower()) if len(request)>1 else cmd
                            row = {"profile": profile, "candidate_profile":candidate_profile, "connection_reset":reset, "command": sub if sub in commands else cmd, "resp": version, "case": label,
                                "request": [x.hex() if isinstance(x, bytes) else str(x) for x in request],
                                "reference": left, "candidate": right, "wire_equal": left == right,
                                "equal": equivalent(label, left, right),
                                "comparison": "unordered multiset" if label in
                                    ("collection sort unordered set output", "set member expiry unordered output", "administration unordered names")
                                    else "exact RESP type and value"}
                            from server_cases import compare as compare_diagnostic
                            diagnostic = compare_diagnostic(label, left, right, bounds)
                            if label == "builtin command help" or request[:2] == ["COMMAND", "HELP"]:
                                def shape(reply):
                                    if cmd == "exec" and reply[0] == "*":
                                        return ["*", [help_shape(q, v) for q, v in zip(queued, reply[1], strict=True)]]
                                    return help_shape(request, reply)
                                diagnostic = (shape(left) == shape(right), "HELP syntax and RESP types")
                            if request == ["COMMAND", "COUNT"]:
                                omitted = COMPATIBILITY_SCOPE["scripting"]["commands"]
                                diagnostic = (left[0] == right[0] == ":" and int(left[1]) - len(omitted) == int(right[1]),
                                              "reference count minus explicitly unsupported scripting commands")
                            elif request == ["ACL", "CAT"]:
                                scripting = ["$", b"scripting".hex()]
                                diagnostic = (left[0] == right[0] == "*" and scripting not in right[1]
                                              and sorted(left[1]) == sorted([*right[1], scripting]),
                                              "same categories except scripting")
                            if diagnostic is not None:
                                row["equal"], row["comparison"] = diagnostic
                                row["scope"] = ("clock bounds" if label == "server clock bounds" else
                                                "command metadata" if label in ("command key specification maps", "command documentation maps") else
                                                "diagnostic schema")
                                if label == "server clock bounds":
                                    row["request_wall_clock_ns"] = bounds
                            observations.append(row)
                            barrier = settle_reference_index(a, request, left)
                            if barrier is not None:
                                row["following_read_barrier"] = barrier
                            if left == ["+", "QUEUED"]:
                                queued.append(request)
                            elif cmd == "exec":
                                if left[0] == "*" and isinstance(left[1], list):
                                    for queued_request, result in zip(queued, left[1]):
                                        settle_reference_index(a, queued_request, result)
                                queued = []
                            elif cmd in ("discard", "reset"):
                                queued = []
                            if reset:
                                put_jsonl(args.output / "observations.jsonl", observations)
                                put_jsonl(args.output / "inventory.jsonl", [inventory[n] for n in sorted(inventory)])
                                a.close()
                                if b is not None:
                                    b.close()
                                try:
                                    a = Connection(redis,version)
                                    b = Connection(candidate_port,version) if candidate_port is not None else None
                                    queued = []
                                except Exception as error:
                                    (args.output / "incomplete.json").write_text(json.dumps({
                                        "request": observations[-1]["request"], "resp": version,
                                        "error": str(error), "reference_version": VERSION,
                                        "completed": False,
                                    }, indent=2)+"\n")
                                    raise
                        if profile in ("distribution", "sentinel"):
                            for name, item in sorted(commands.items()):
                                words = name.split("|")
                                if not unsupported_command(name) and abs(item["arity"]) > len(words):
                                    probe("insufficient arguments", words)
                        if profile == "distribution":
                            from scenarios import commands_for
                            for label, request in commands_for(version):
                                if not unsupported_request(request):
                                    probe(label, request)
                        elif profile == "cluster":
                            for request in (["CLUSTER", "KEYSLOT", "{a}:1"], ["SELECT", "1"], ["GET", "unassigned"]):
                                probe("cluster without slot assignment", request)
                        elif profile == "sentinel":
                            probe("no monitored masters", ["SENTINEL", "MASTERS"])
                    finally:
                        a.close()
                        if b is not None:
                            b.close()
    args.output.mkdir(parents=True, exist_ok=True)
    put_jsonl(args.output / "inventory.jsonl", [inventory[name] for name in sorted(inventory)])
    put_jsonl(args.output / "observations.jsonl", observations)
    flows = []
    if not args.skip_flows:
        from matrix_flows import collect_flows
        flows = collect_flows(args, inventory)
    coverage = coverage_rows(inventory, observations, flows)
    put_jsonl(args.output / "coverage.jsonl", coverage)
    (args.output / "failures.json").write_text(json.dumps(
        [x for x in observations if not x["equal"]], indent=2) + "\n")
    from collections import Counter
    meta = {"command_observation_status":dict(Counter(x["observation_status"] for x in coverage)),
            "reference_version": VERSION, "profiles": setup, "module_versions": module_versions,
            "profiles_counts": {p: sum(p in row["profiles"] for row in inventory.values()) for p in setup},
            "unique_commands_and_subcommands": len(inventory), "observations": len(observations),
            "compatibility_scope": COMPATIBILITY_SCOPE,
            "unsupported_catalog_entries": sorted(name for name in inventory if unsupported_command(name)),
            "identical_observations": sum(x["equal"] for x in observations),
            "candidate_modes": mode_results,
            "candidate_binary_sha256": candidate_digest,
            "reference_binary_sha256": digest(args.redis_server),
            "candidate_binary_unchanged": digest(args.nazo) == candidate_digest,
            "integration_flows": len(flows), "passed_integration_flows": sum(x["passed"] for x in flows)}
    (args.output / "summary.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n")
    print(json.dumps(meta, sort_keys=True))
    return (meta["candidate_binary_unchanged"] and all(x["equal"] for x in observations)
            and all(x["passed"] for x in flows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("redis-server", "redis-cli", "modules", "redis-source", "nazo", "output"):
        parser.add_argument("--" + flag, type=lambda s: Path(s).resolve(), required=True)
    parser.add_argument("--skip-flows", action="store_true", help="Only run the direct command matrix")
    args = parser.parse_args()
    raise SystemExit(0 if collect(args) else 1)
