#!/usr/bin/env python3
"""Regenerate the inventory and scoped wire comparisons using disposable local servers."""
import argparse
from contextlib import contextmanager, nullcontext
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from wire import Connection, equivalent

VERSION = "8.12.0"
PROFILE_MODULES = ("redisbloom", "redisearch", "rejson", "redistimeseries")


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


def collect(args):
    inventory, observations, module_versions = {}, [], {}
    args.output.mkdir(parents=True, exist_ok=True)
    candidate_dir = args.output / "candidate"
    candidate_dir.mkdir(exist_ok=True)
    reply_schemas = schemas(args.redis_source)
    setup = {"bare": "bare executable", "distribution": "release configuration modules",
             "cluster": "cluster enabled, unassigned slots", "sentinel": "sentinel mode"}
    with running([args.nazo, "127.0.0.1:0", "16"], candidate_dir) as nazo:
        for profile in setup:
            candidate_profile = "cluster" if profile == "cluster" else "standalone"
            cluster_directory = args.output / "candidate-cluster"
            cluster_directory.mkdir(exist_ok=True)
            command = [args.nazo, "127.0.0.1:0", "16"]
            if profile == "cluster":
                with socket.socket() as bus:
                    bus.bind(("127.0.0.1", 0))
                    bus_port = bus.getsockname()[1]
                command += ["--cluster-enabled", "yes", "--cluster-port", str(bus_port),
                            "--cluster-bus-port-protected-mode", "no",
                            "--cluster-config-file", str(cluster_directory / "nodes.conf")]
            candidate = running(command, cluster_directory) if profile == "cluster" else nullcontext(nazo)
            with reference(args, profile) as redis, candidate as candidate_port:
                info = subprocess.check_output([args.redis_cli, "--raw", "-p", str(redis), "INFO", "SERVER"]).decode()
                if f"redis_version:{VERSION}\r\n" not in info:
                    raise ValueError("reference version mismatch")
                commands = catalog(args, redis)
                if profile != "sentinel":
                    module_versions[profile] = {m["name"]: m["ver"] for m in redis_json(args, redis, "MODULE", "LIST")}
                for name, item in commands.items():
                    row = inventory.setdefault(name, {"name": name, **item, "profiles": [], "behavior": "unverified"})
                    row["profiles"].append(profile)
                    if name in reply_schemas:
                        row["reference_reply_schema"] = reply_schemas[name]
                    elif "reference_reply_schema" not in row:
                        row["reference_reply_schema"] = None
                for version in (2, 3):
                    a, b = Connection(redis, version), Connection(candidate_port, version)
                    try:
                        def probe(label, request):
                            nonlocal a,b
                            values=[];reset=False
                            for endpoint in (a,b):
                                try:
                                    values.append(endpoint.request(*request))
                                except (OSError, EOFError, ValueError) as error:
                                    values.append(["transport-error",type(error).__name__,str(error)])
                                    reset=True
                            left,right=values
                            cmd=str(request[0]).lower()
                            sub=(cmd+"|"+str(request[1]).lower()) if len(request)>1 else cmd
                            observations.append({"profile": profile, "candidate_profile":candidate_profile, "connection_reset":reset, "command": sub if sub in commands else cmd, "resp": version, "case": label,
                                "request": [x.hex() if isinstance(x, bytes) else str(x) for x in request],
                                "reference": left, "candidate": right, "wire_equal": left == right,
                                "equal": equivalent(label, left, right)})
                            if reset:
                                put_jsonl(args.output / "observations.jsonl", observations)
                                put_jsonl(args.output / "inventory.jsonl", [inventory[n] for n in sorted(inventory)])
                                a.close();b.close()
                                try:
                                    a,b=Connection(redis,version),Connection(candidate_port,version)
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
                                if abs(item["arity"]) > len(words):
                                    probe("insufficient arguments", words)
                        if profile == "distribution":
                            from scenarios import commands_for
                            for label, request in commands_for(version):
                                probe(label, request)
                        elif profile == "cluster":
                            for request in (["CLUSTER", "KEYSLOT", "{a}:1"], ["SELECT", "1"], ["GET", "unassigned"]):
                                probe("cluster without slot assignment", request)
                        elif profile == "sentinel":
                            probe("no monitored masters", ["SENTINEL", "MASTERS"])
                    finally:
                        a.close()
                        b.close()
    args.output.mkdir(parents=True, exist_ok=True)
    put_jsonl(args.output / "inventory.jsonl", [inventory[name] for name in sorted(inventory)])
    put_jsonl(args.output / "observations.jsonl", observations)
    coverage = {}
    for name, item in inventory.items():
        cases = [x for x in observations if x["command"] == name]
        arity = [x for x in cases if x["case"] == "insufficient arguments"]
        behavior = [x for x in cases if x["case"] != "insufficient arguments"]
        mismatches = sum(not x["equal"] for x in cases)
        status = ("observed difference" if mismatches else "matched exercised scenarios" if behavior
                  else "arity observation only" if arity else "unverified")
        coverage[name] = {"command":name, "family":item["family"], "profiles":item["profiles"],
                          "arity_observations":len(arity), "behavior_observations":len(behavior),
                          "matched_behavior_observations":sum(x["equal"] for x in behavior),
                          "differences":mismatches, "observation_status":status,
                          "full_command_semantics":"unverified"}
    put_jsonl(args.output / "coverage.jsonl", [coverage[name] for name in sorted(coverage)])
    from collections import Counter
    meta = {"command_observation_status":dict(Counter(x["observation_status"] for x in coverage.values())),
            "reference_version": VERSION, "profiles": setup, "module_versions": module_versions,
            "profiles_counts": {p: sum(p in row["profiles"] for row in inventory.values()) for p in setup},
            "unique_commands_and_subcommands": len(inventory), "observations": len(observations),
            "identical_observations": sum(x["equal"] for x in observations)}
    (args.output / "summary.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n")
    print(json.dumps(meta, sort_keys=True))
    return all(x["equal"] for x in observations)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("redis-server", "redis-cli", "modules", "redis-source", "nazo", "output"):
        parser.add_argument("--" + flag, type=lambda s: Path(s).resolve(), required=True)
    args = parser.parse_args()
    raise SystemExit(0 if collect(args) else 1)
