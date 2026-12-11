#!/usr/bin/env python3
"""Common parent/candidate TCP tracking oracle for PR #158, session C.

Run with --binary PATH --output NEW_DIRECTORY. This is correctness evidence,
not a benchmark. Memory, Write and Sync use the same explicit expectations.
Only owned loopback services are started. Binary-safe raw wire and server logs
are retained by network_semantics.py, including failed or interrupted cases.
"""
import argparse
import json
import math
import os
from pathlib import Path
import signal

import network_semantics as wire


OK = ["+", "OK"]
QUEUED = ["+", "QUEUED"]
GET_ARITY = ["-", "ERR wrong number of arguments for 'get' command"]
EXEC_ABORT = ["-", "EXECABORT Transaction discarded because of previous errors."]


def expect(client, expected, *args):
    response = client.request(*args)
    client.report.equal(f"{wire.atom(args[0]).decode('ascii')} reply", response, expected)
    return response


def keys_for(report, *suffixes):
    prefix = b"tracking\0\xff:" + report.current.encode() + b":"
    return tuple(prefix + suffix.encode() for suffix in suffixes)


def tracking_flags(client, mode=None, selected=False):
    reply = client.request("CLIENT", "TRACKINGINFO")
    check = client.report.equal
    check("TRACKINGINFO aggregate matches current protocol", reply[0], "%" if client.protocol == 3 else "*")
    if client.protocol == 3:
        pairs = reply[1]
    else:
        check("TRACKINGINFO RESP2 pairs are complete", len(reply[1]) % 2, 0)
        pairs = list(zip(reply[1][::2], reply[1][1::2]))
    flags = [value for key, value in pairs if key == wire.bulk(b"flags")]
    check("TRACKINGINFO has one flags field", len(flags), 1)
    check("TRACKINGINFO flag collection type", flags[0][0], "~" if client.protocol == 3 else "*")
    wanted = [b"off"] if mode is None else [b"on", mode.lower().encode()]
    if selected:
        wanted.append(b"caching-yes" if mode == "OPTIN" else b"caching-no")
    # RESP3 flags are a set. Compare every element, including duplicates, while
    # retaining the actual order in raw wire and the reply observation.
    check("tracking flags and one-shot selection", sorted(flags[0][1], key=repr),
          sorted([wire.bulk(value) for value in wanted], key=repr))


def enable(client, mode):
    expect(client, OK, "CLIENT", "TRACKING", "ON", mode)
    tracking_flags(client, mode)


def select_once(client, mode):
    expect(client, OK, "CLIENT", "CACHING", "YES" if mode == "OPTIN" else "NO")
    tracking_flags(client, mode, selected=True)


def invalidation(key):
    return [">", [wire.bulk(b"invalidate"), ["*", [wire.bulk(key)]]]]


def pushes_before_barrier(client):
    # PING consumes a pending CACHING selection. Call this only after all reads
    # and the direct CLIENT TRACKINGINFO checks for a scenario are finished.
    marker = b"tracking-barrier\0:" + str(client.report.sequence).encode()
    client.send(wire.frame(("PING", marker))[0], "push ordering barrier after tested reads")
    events = []
    for _ in range(16):
        reply = client.read()
        if reply == wire.bulk(marker):
            return events
        client.report.equal("only complete pushes precede barrier reply", reply[0], ">")
        events.append(reply)
    raise AssertionError("push barrier exceeded 16 frames without its reply")


def publish_and_check(reader, writer, keys, expected_keys):
    for index, key in enumerate(keys):
        expect(writer, OK, "SET", key, b"changed\0\xff\r\n" + str(index).encode())
    reader.report.equal("exact invalidations in publication order", pushes_before_barrier(reader),
                        [invalidation(key) for key in expected_keys])
    for key in keys:
        expect(writer, OK, "SET", key, b"second\0\xff\r\n")
    reader.report.equal("invalidated registrations retire once", pushes_before_barrier(reader), [])


def one_shot(server, mode, error_kind=None):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        first, second = keys_for(server.report, "first", "second")
        enable(reader, mode)
        select_once(reader, mode)
        selected = True
        if error_kind == "client":
            expect(reader, ["-", "ERR syntax error"], "CLIENT", "CACHING", "MAYBE")
            tracking_flags(reader, mode, selected=True)
        elif error_kind == "ordinary":
            expect(reader, GET_ARITY, "GET")
            selected = False
            tracking_flags(reader, mode)
        expect(reader, wire.nil(3), "GET", first)
        tracking_flags(reader, mode)
        expect(reader, wire.nil(3), "GET", second)
        tracking_flags(reader, mode)
        if mode == "OPTIN":
            remembered = [first] if selected else []
        else:
            remembered = [second] if selected else [first, second]
        publish_and_check(reader, writer, (first, second), remembered)


def exec_enables_tracking(server):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        inside, after = keys_for(server.report, "inside", "after")
        tracking_flags(reader)
        expect(reader, OK, "MULTI")
        expect(reader, QUEUED, "CLIENT", "TRACKING", "ON", "OPTIN")
        expect(reader, QUEUED, "CLIENT", "CACHING", "YES")
        expect(reader, QUEUED, "GET", inside)
        expect(reader, ["*", [OK, OK, wire.nil(3)]], "EXEC")
        tracking_flags(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", after)
        tracking_flags(reader, "OPTIN")
        publish_and_check(reader, writer, (inside, after), [inside])


def multi_keeps_selection(server):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        first, second, after = keys_for(server.report, "first", "second", "after")
        enable(reader, "OPTIN")
        select_once(reader, "OPTIN")
        expect(reader, OK, "MULTI")
        expect(reader, QUEUED, "GET", first)
        expect(reader, QUEUED, "GET", second)
        expect(reader, ["*", [wire.nil(3), wire.nil(3)]], "EXEC")
        tracking_flags(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", after)
        publish_and_check(reader, writer, (first, second, after), [first, second])


def transaction_ends_selection(server, kind):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        inside, after, conflict = keys_for(server.report, "inside", "after", "conflict")
        enable(reader, "OPTIN")
        if kind == "watch":
            # WATCH is an ordinary command and would consume a previous choice.
            expect(reader, OK, "WATCH", conflict)
        select_once(reader, "OPTIN")
        expect(reader, OK, "MULTI")
        expect(reader, QUEUED, "GET", inside)
        if kind == "watch":
            expect(writer, OK, "SET", conflict, b"conflicting\0write")
            expect(reader, wire.nil(3), "EXEC")
        elif kind == "poisoned":
            expect(reader, GET_ARITY, "GET")
            expect(reader, EXEC_ABORT, "EXEC")
        else:
            expect(reader, OK, "DISCARD")
        tracking_flags(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", after)
        publish_and_check(reader, writer, (inside, after), [])


def retired_selection(server, kind):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        first, second = keys_for(server.report, "first", "second")
        enable(reader, "OPTIN")
        select_once(reader, "OPTIN")
        if kind == "reset":
            expect(reader, ["+", "RESET"], "RESET")
            reader.protocol = 2
            # Inspect OFF before HELLO: HELLO itself is an ordinary command and
            # could hide an incorrectly retained one-shot selection.
            tracking_flags(reader)
            reader.hello(3)
        else:
            expect(reader, OK, "CLIENT", "TRACKING", "OFF")
            tracking_flags(reader)
        enable(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", first)
        tracking_flags(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", second)
        publish_and_check(reader, writer, (first, second), [])


def observe_lua_worker(server, phase):
    try:
        tasks = [{"tid": int(path.parent.name), "name": path.read_text().strip()}
                 for path in Path(f"/proc/{server.process.pid}/task").glob("*/comm")]
    except (OSError, ValueError) as error:
        raise wire.FixtureError("cannot observe owned Linux server workers") from error
    workers = [task for task in tasks if task["name"] == "nazo-lua"]
    server.report.event("lua_worker_observed", phase=phase, workers=workers)
    if len(workers) != 1:
        raise wire.FixtureError("exactly one configured nazo-lua worker was not observed")
    return workers[0]["tid"]


def lua_return_consumes_selection(server):
    with wire.Connection(server, 3, "reader") as reader, wire.Connection(server, 3, "writer") as writer:
        inside, after = keys_for(server.report, "inside", "after")
        value = b"lua\0\xff\r\nvalue"
        expect(writer, OK, "SET", inside, value)
        enable(reader, "OPTIN")
        select_once(reader, "OPTIN")
        before = observe_lua_worker(server, "before EVAL_RO")
        expect(reader, wire.bulk(value), "EVAL_RO", b"return redis.call('GET', KEYS[1])", 1, inside)
        tracking_flags(reader, "OPTIN")
        expect(reader, wire.nil(3), "GET", after)
        server.report.equal("same configured Lua owner survives return to TCP",
                            observe_lua_worker(server, "after following GET"), before)
        publish_and_check(reader, writer, (inside, after), [inside])


def run_mode(binary, output, report, mode):
    root = output / mode
    root.mkdir()
    server = wire.Server(binary, mode, root, report)
    try:
        with report.case(mode + "/startup") as startup:
            server.start()
        if startup["status"] != "passed":
            return
        cases = []
        for choice in ("OPTIN", "OPTOUT"):
            for error_kind in (None, "client", "ordinary"):
                label = choice.lower() + "/" + (error_kind + "-error" if error_kind else "one-shot")
                cases.append((label, lambda choice=choice, kind=error_kind: one_shot(server, choice, kind)))
        cases += [
            ("exec-enables-from-off", lambda: exec_enables_tracking(server)),
            ("multi-keeps-selection-through-exec", lambda: multi_keeps_selection(server)),
            ("watch-abort-consumes-selection", lambda: transaction_ends_selection(server, "watch")),
            ("poisoned-exec-consumes-selection", lambda: transaction_ends_selection(server, "poisoned")),
            ("discard-consumes-selection", lambda: transaction_ends_selection(server, "discard")),
            ("off-reenable-discards-selection", lambda: retired_selection(server, "off")),
            ("reset-reenable-discards-selection", lambda: retired_selection(server, "reset")),
            ("lua-worker-return-consumes-selection", lambda: lua_return_consumes_selection(server)),
        ]
        for label, run in cases:
            with report.case(mode + "/" + label):
                run()
    finally:
        server.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--timeout-seconds", type=float, default=180)
    args = parser.parse_args()
    binary, output = args.binary.resolve(), args.output.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error("--binary must identify an existing executable")
    if output.exists():
        parser.error("--output must be a new directory; existing evidence is preserved")
    if not math.isfinite(args.timeout_seconds) or args.timeout_seconds <= 0:
        parser.error("--timeout-seconds must be finite and positive")
    output.mkdir(parents=True)
    report = wire.Report(output, binary)
    report.data.update(
        script=str(Path(__file__).resolve()), script_sha256=wire.digest(__file__),
        common_fixture=str(Path(wire.__file__).resolve()), common_fixture_sha256=wire.digest(wire.__file__),
        timeout_seconds=args.timeout_seconds, protocol=3, modes=["memory", "write", "sync"],
        expected_semantics="Identical explicit parent/candidate expectations; no acceptance of a changed transcript",
        recovery_scope="No recovery or power-loss claim; Write and Sync exercise their real command completion paths",
        lua_scope="Real TCP EVAL_RO followed by ordinary GET; configured Linux worker observed before and after",
    )

    def abort(signum, _frame):
        reason = ("whole-suite wall-time budget expired" if signum == signal.SIGALRM
                  else f"received {signal.Signals(signum).name}")
        raise wire.HarnessAbort(reason)

    handlers = {number: signal.signal(number, abort)
                for number in (signal.SIGALRM, signal.SIGTERM, signal.SIGINT)}
    signal.setitimer(signal.ITIMER_REAL, args.timeout_seconds)
    try:
        for mode in ("memory", "write", "sync"):
            run_mode(binary, output, report, mode)
        report.data["complete"] = True
    except wire.HarnessAbort as error:
        report.data["aborted"] = {"at": wire.now(), "reason": str(error)}
        report.event("suite_aborted", reason=str(error))
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        for server in report.owned_servers:
            try:
                server.close()
            except Exception as error:
                detail = {"phase": server.phase, "error": repr(error)}
                report.data.setdefault("cleanup_errors", []).append(detail)
                report.event("cleanup_failure", **detail)
        report.data["finished_at"] = wire.now()
        report.save()
        report.events.close()
        for number, handler in handlers.items():
            signal.signal(number, handler)
    print(json.dumps({"report": str(output / "report.json"), **report.data["counts"]}))
    return int(bool(report.data["counts"]["failed"] or not report.data["complete"]
                    or report.data.get("cleanup_errors")))


if __name__ == "__main__":
    raise SystemExit(main())
