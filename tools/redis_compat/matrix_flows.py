"""Reuse real multi-connection tests without claiming raw dynamic replies match.

The command matrix has exact per-request comparisons. These additional flows
already assert authentication, connection state, blocking, IDs, and recovery
properties that cannot be represented as one deterministic reply. A passing
flow is a separate coverage category. Every raw request/reply remains available
and no command is promoted to full semantic compatibility.
"""
from collections import Counter
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import tempfile

from wire import recording


def command_name(row, inventory):
    args = [bytes.fromhex(word).decode("utf8", errors="backslashreplace").lower()
            for word in row["request_hex"][:2]]
    subcommand = "|".join(args)
    return subcommand if subcommand in inventory else args[0]


def collect_flows(args, inventory):
    import acl_cases
    import client_cases
    import debug_cases
    import database_swap
    import hash_import
    import streams
    import pubsub
    import access_transactions
    import client_tracking
    import function_registration
    import lolwut
    import memory_metadata
    import monitor
    import replconf
    import session_controls
    import sentinel
    from matrix import reference

    flows = []
    trace_path = args.output / "flow-observations.jsonl"
    with trace_path.open("w", encoding="utf8") as trace:
        def compare(name, protocol, module, launch, exercise):
            records = {"reference": [], "candidate": []}
            returned, errors = {}, {}
            with ExitStack() as stack:
                for role in records:
                    try:
                        port = launch(stack, role)
                        with recording() as actual:
                            records[role] = actual
                            returned[role] = exercise(port, protocol)
                    except Exception as error:
                        errors[role] = repr(error)
            passed = not errors and returned["reference"] == returned["candidate"]
            counts = {role: Counter(command_name(row, inventory) for row in actual if "request_hex" in row)
                      for role, actual in records.items()}
            successful = {role: Counter(command_name(row, inventory) for row in actual
                                       if "request_hex" in row and row.get("response", ["-"])[0] != "-"
                                       and row.get("response") not in (None, ["+", "QUEUED"]))
                          for role, actual in records.items()}
            commands = sorted(counts["reference"].keys() & counts["candidate"].keys())
            item = {"name": f"{name}/RESP{protocol}", "protocol": protocol,
                    "source": str(Path(module.__file__).relative_to(Path(__file__).parents[2])),
                    "source_sha256": hashlib.sha256(Path(module.__file__).read_bytes()).hexdigest(),
                    "runner_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                    "passed": passed, "commands": commands,
                    "command_observations": counts, "successful_observations": successful,
                    "successful_commands": sorted(successful["reference"].keys() & successful["candidate"].keys()),
                    "errors": errors,
                    "comparison": "existing flow assertions plus returned semantic observations",
                    "full_command_semantics": "unverified"}
            if not errors and not passed:
                item["mismatches"] = [
                    {"index": index, "reference": left, "candidate": right}
                    for index, (left, right) in enumerate(zip(returned["reference"], returned["candidate"]))
                    if left != right
                ]
                item["returned_lengths"] = {role: len(value) for role, value in returned.items()}
            for role, actual in records.items():
                for row in actual:
                    trace.write(json.dumps({"flow": item["name"], "role": role, **row},
                                           sort_keys=True) + "\n")
            trace.flush()
            flows.append(item)

        def standard_launch(stack, role):
            return acl_cases.launch(stack, args.redis_server if role == "reference" else args.nazo,
                                    role == "candidate")

        def debug_launch(stack, role):
            return debug_cases.launch(stack, args.redis_server if role == "reference" else args.nazo,
                                      role == "candidate", "yes")

        def acl_file_launch(stack, role):
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            port = acl_cases.launch(stack, args.redis_server if role == "reference" else args.nazo,
                                    role == "candidate", aclfile="user default on nopass ~* &* +@all\n",
                                    directory=directory)
            return port, directory / "users.acl"

        def native_launch(stack, role):
            if role == "reference":
                return stack.enter_context(reference(args, "distribution"))
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            return stack.enter_context(streams.server(args.nazo, directory, "sync-group"))

        def sentinel_launch(stack, role):
            if role == "reference":
                return stack.enter_context(reference(args, "sentinel"))
            from matrix import running
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            return stack.enter_context(running([args.nazo, "127.0.0.1:0", "16", "--sentinel"], directory))

        def sentinel_protocol(port, protocol):
            from contextlib import closing
            from wire import Connection
            with closing(Connection(port, protocol)) as connection:
                identity = connection.request("SENTINEL", "MYID")
                assert identity[0] == "$" and identity[1] is not None
                raw = bytes.fromhex(identity[1])
                assert len(raw) == 40 and all(c in b"0123456789abcdef" for c in raw)
                assert connection.request("SENTINEL", "MYID") == identity
            return [(request, comparable) for request, _, comparable in sentinel.commands(port, protocol)]

        for protocol in (2, 3):
            compare("ACL live permissions", protocol, acl_cases, standard_launch, acl_cases.exercise)
            compare("ACL file reload and denial log", protocol, acl_cases, acl_file_launch,
                    lambda fixture, version: acl_cases.persisted_permissions(fixture[0], version, fixture[1]))
            compare("client lifecycle", protocol, client_cases, standard_launch, client_cases.run_at)
            compare("DEBUG reload", protocol, debug_cases, debug_launch, debug_cases.exercise)
            compare("Stream delivery and clocks", protocol, streams, native_launch, streams.exchange)
            compare("prepared hash sessions", protocol, hash_import, native_launch, hash_import.exchange)
            compare("database exchange watches and blocking", protocol, database_swap, native_launch, database_swap.exchange)
            compare("pubsub memberships, delivery, EXEC and Lua", protocol, pubsub, native_launch, pubsub.matrix_flow)
            compare("tracking redirects and causal invalidation", protocol, client_tracking, standard_launch, client_tracking.suite)
            compare("connection controls inside EXEC", protocol, session_controls, standard_launch, session_controls.exercise)
            compare("MONITOR command stream and redaction", protocol, monitor, standard_launch, monitor.exercise)
            compare("replication handshake options", protocol, replconf, standard_launch, replconf.exercise)
            compare("LOLWUT version and protocol", protocol, lolwut, standard_launch, lolwut.exercise)
            compare("Lua and EXEC logical access", protocol, access_transactions, standard_launch, access_transactions.exercise)
            compare("logical memory metadata", protocol, memory_metadata, standard_launch, memory_metadata.exercise)
            compare("function registration and binary restore", protocol, function_registration, standard_launch,
                    lambda port, version: function_registration.flow(port, version)[0])
            compare("Sentinel control protocol and identity", protocol, sentinel, sentinel_launch, sentinel_protocol)
    (args.output / "flows.json").write_text(json.dumps(flows, indent=2, sort_keys=True) + "\n")
    return flows
