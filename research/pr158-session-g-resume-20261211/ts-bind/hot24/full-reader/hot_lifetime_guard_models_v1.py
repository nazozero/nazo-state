#!/usr/bin/env python3
"""Focused synthetic tests for independently authored Hot24 lifetime guards.

This author wrote the Hot24 producer, but did not write the reader under test.
No original artifact, product, service, workload or network is opened or run.
Both readers must be frozen by SHA before this script may be invoked. A failed
case remains in the first, exclusively created output; an unrelated exception
never counts as a successful rejection test.
"""
import argparse
import copy
import datetime as dt
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True
ZERO = dt.datetime(2026, 12, 11, tzinfo=dt.timezone.utc)
PAIR_ORDER = [
    ["candidate", "baseline"], ["baseline", "candidate"],
    ["baseline", "candidate"], ["candidate", "baseline"],
    ["candidate", "baseline"], ["baseline", "candidate"],
]


def utc(milliseconds):
    assert type(milliseconds) is int
    return (ZERO + dt.timedelta(milliseconds=milliseconds)).isoformat()


def done(start, end, pid=1001):
    # Deliberately no monotonic fields: these new guards compare UTC to UTC.
    return {"started_at": utc(start), "ended_at": utc(end), "pid": pid}


def wal(observed):
    return {"observed_at": utc(observed)}


def period(start, end):
    return {"started_at": utc(start), "finished_at": utc(end)}


def identity(path):
    raw = path.read_bytes()
    return {"path": str(path.resolve()), "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest()}


def load_reader(path, expected):
    proof = identity(path)
    if proof["sha256"] != expected:
        raise ValueError("reader does not match explicitly frozen SHA: " + str(path))
    if str(path.parent.resolve()) not in sys.path:
        sys.path.insert(0, str(path.parent.resolve()))
    name = path.stem
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module, proof


class GuardRejected(Exception):
    pass


class Guard:
    def __init__(self):
        self.calls = []

    def __call__(self, value, message):
        self.calls.append({"passed": bool(value), "message": str(message)})
        if not value:
            raise GuardRejected(str(message))


def reader_instance(functional, check, captures=None):
    value = functional.Functional.__new__(functional.Functional)
    value.check = check
    value.checks = 0
    value.capture_periods = copy.deepcopy(captures or {})
    return value


def persistence_fixture(kind):
    if kind == "embedded":
        return dict(initial=[done(0, 10000)], before=[wal(12000)],
                    reopened=[], after=[wal(40000)], replay=done(20000, 30000, 1002))
    if kind == "tcp":
        return dict(initial=[done(0, 10000)], before=[wal(12000)],
                    reopened=[done(20000, 30000, 1002)], after=[wal(40000)],
                    replay=done(22000, 24000, 1003))
    if kind == "two-nodes":
        return dict(initial=[done(0, 10000), done(1000, 11000, 1002)],
                    before=[wal(12000), wal(13000)],
                    reopened=[done(20000, 30000, 1003), done(21000, 31000, 1004)],
                    after=[wal(40000), wal(41000)], replay=None)
    raise ValueError("unknown synthetic persistence scope")


def plan_and_processes():
    """576 distinct observations, using the fixed 12 KV + 12 TS shape.

    Per-observation process types follow the corresponding surface/mode. This
    is an isolated test of lifetime aggregation, not a fabricated full artifact.
    All measured windows initially have a gap; service/reopen tail mutations
    below leave those measured windows unchanged.
    """
    cells = []
    for surface in ("commands", "tcp"):
        for mode in ("memory", "write", "sync"):
            for workload in ("kv-get", "kv-set"):
                cells.append(dict(surface=surface, mode=mode, workload=workload, facet="idle-kv"))
    for mode, workloads in (
        ("memory", ("queryindex", "mget", "mrange-regular", "mrange-aggregate",
                    "mrange-latest", "mrange-large-regular", "mrange-short-raw", "mrange-large-irregular")),
        ("write", ("mrange-short-raw", "mrange-large-irregular")),
        ("sync", ("mrange-short-raw", "mrange-large-irregular")),
    ):
        for workload in workloads:
            cells.append(dict(surface="tcp-two-nodes", mode=mode, workload=workload, facet="distributed-hot"))
    assert len(cells) == 24
    plan = dict(cells_in_order=cells, pair_order=copy.deepcopy(PAIR_ORDER),
                aa_roles={"candidate": "baseline", "baseline": "baseline"},
                ab_roles={"candidate": "candidate", "baseline": "baseline"})
    processes, folders = {}, []
    for index, cell in enumerate(cells):
        for phase in ("aa", "ab"):
            for pair, order in enumerate(PAIR_ORDER):
                for position, role in enumerate(order):
                    folder = f"cells/{index:02d}/{phase}/pair-{pair}-{position}-{role}"
                    base = len(folders) * 100000
                    folders.append(folder)
                    processes[folder + "/measurement"] = done(base + 10000, base + 20000)
                    if cell["surface"] == "tcp":
                        processes[folder + "/server-initial"] = done(base, base + 40000, 1002)
                        if cell["mode"] != "memory":
                            processes[folder + "/server-reopen"] = done(base + 45000, base + 60000, 1003)
                            processes[folder + "/reopen-driver"] = done(base + 48000, base + 52000, 1004)
                    elif cell["surface"] == "commands":
                        if cell["mode"] != "memory":
                            processes[folder + "/reopen-driver"] = done(base + 30000, base + 40000, 1002)
                    else:
                        processes[folder + "/coordinator-initial"] = done(base, base + 40000, 1002)
                        processes[folder + "/peer-initial"] = done(base + 1000, base + 39000, 1003)
                        if cell["mode"] != "memory":
                            processes[folder + "/coordinator-reopen"] = done(base + 45000, base + 60000, 1004)
                            processes[folder + "/peer-reopen"] = done(base + 46000, base + 59000, 1005)
    assert len(folders) == 576 and len(set(folders)) == 576
    return plan, processes, folders


def result_counts(value, expected_intervals, expected_unknown):
    if not isinstance(value, dict):
        raise AssertionError("guard result is not an explicit interval/unknown object")
    intervals, unknown = value["intervals"], value["unknown"]
    if len(intervals) != expected_intervals or len(unknown) != expected_unknown:
        raise AssertionError("wrong independently expected interval/unknown counts")
    return value


def summarize_result(value):
    if isinstance(value, dict) and "intervals" in value and "unknown" in value:
        return {"interval_count": len(value["intervals"]), "unknown_count": len(value["unknown"]),
                "full_return_sha256": hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()}
    return value


def run_models(functional, outer):
    rows = []

    def exercise(name, invoke, *, reject=None, detail=None):
        check = Guard()
        row = dict(name=name, expected="reject" if reject else "accept", scope=detail, passed=False)
        try:
            value = invoke(check)
            row.update(actual="accept", result=summarize_result(value), passed=reject is None)
        except GuardRejected as error:
            message = str(error)
            row.update(actual="guard_rejection", actual_gate_message=message,
                       expected_gate_pattern=reject,
                       passed=reject is not None and re.search(reject, message, re.IGNORECASE) is not None)
        except Exception as error:
            # A KeyError or fixture error must never make a negative case pass.
            row.update(actual="unexpected_exception", error=type(error).__name__ + ": " + str(error))
        row["guard_checks"] = len(check.calls)
        row["failed_guard_messages"] = [x["message"] for x in check.calls if not x["passed"]]
        rows.append(row)

    def persistence(kind, fixture):
        def invoke(check):
            instance = reader_instance(functional, check)
            return instance.persistence_order(**copy.deepcopy(fixture))
        return invoke

    for kind in ("embedded", "tcp", "two-nodes"):
        exercise("valid-" + kind + "-persistence", persistence(kind, persistence_fixture(kind)),
                 detail="actual initial lifetime -> before WAL -> restart/replay -> after WAL")

    fixture = persistence_fixture("embedded")
    fixture.update(initial=[done(0, 10000)], before=[wal(10000)],
                   replay=done(10000, 20000, 1002), after=[wal(20000)])
    exercise("valid-equal-UTC-endpoints", persistence("embedded", fixture),
             detail="equal endpoints remain legal; no additional timing threshold")

    mutations = [
        ("before-WAL-precedes-initial-exit", "embedded", lambda f: f["before"][0].update(observed_at=utc(9000)), r"before|initial|WAL|exit"),
        ("before-WAL-is-after-restart", "tcp", lambda f: f["before"][0].update(observed_at=utc(21000)), r"before|reopen|restart|WAL"),
        ("embedded-replay-overlaps-initial", "embedded", lambda f: f["replay"].update(started_at=utc(9000)), r"initial|before|reopen|replay|WAL"),
        ("TCP-replay-starts-before-reopened-service", "tcp", lambda f: f["replay"].update(started_at=utc(19000)), r"replay|reopen|life|server"),
        ("TCP-replay-finishes-after-reopened-service", "tcp", lambda f: f["replay"].update(ended_at=utc(31000)), r"replay|reopen|life|server"),
        ("two-nodes-first-restart-precedes-peer-exit", "two-nodes", lambda f: f["reopened"][0].update(started_at=utc(10500)), r"initial|before|reopen|restart|WAL"),
        ("after-WAL-precedes-last-reopened-exit", "two-nodes", lambda f: f["after"][0].update(observed_at=utc(30500)), r"after|WAL|reopen|exit"),
        ("after-WAL-precedes-embedded-replay-exit", "embedded", lambda f: f["after"][0].update(observed_at=utc(29000)), r"after|WAL|replay|exit"),
    ]
    for name, kind, mutate, pattern in mutations:
        fixture = persistence_fixture(kind)
        mutate(fixture)
        exercise(name, persistence(kind, fixture), reject=pattern,
                 detail="one original UTC field differs from accepted fixture")

    folder = "cells/00/aa/pair-0-0-candidate/coordinator-seed-snapshot"
    valid_captures = {
        folder + "/verify-samples-helper": period(1000, 2000),
        folder + "/g_regular_0.dump": period(3000, 4000),
        folder + "/g_regular_0.range": period(5000, 6000),
        folder + "-sibling/unrelated": period(-5000, -1000),
    }

    def capture_call(captures, selected=folder, service=None):
        def invoke(check):
            instance = reader_instance(functional, check, captures)
            return instance.capture_lifetime(selected, service or done(0, 10000))
        return invoke

    exercise("valid-snapshot-helper-and-captures", capture_call(valid_captures),
             detail="helper plus per-key captures inside actual service; sibling prefix excluded")
    exercise("valid-exact-stem-and-equal-boundary", capture_call({folder: period(0, 10000)}),
             detail="standalone capture selected by equality, inclusive live endpoints")
    captures = copy.deepcopy(valid_captures)
    captures[folder + "/verify-samples-helper"]["started_at"] = utc(-1)
    exercise("helper-starts-before-service", capture_call(captures), reject=r"capture|helper|life|server|service",
             detail="one helper timestamp changed; all ordinary captures stay valid")
    captures = copy.deepcopy(valid_captures)
    captures[folder + "/g_regular_0.dump"]["finished_at"] = utc(10001)
    exercise("snapshot-capture-ends-after-service", capture_call(captures), reject=r"capture|life|server|service",
             detail="one ordinary capture timestamp changed; helper remains valid")
    exercise("missing-capture-is-not-vacuous-success", capture_call({folder + "-sibling/only": period(0, 1000)}),
             reject=r"capture|record|period|missing|empty", detail="there is no exact or slash-child selected capture")

    plan, processes, folders = plan_and_processes()

    def observation_call(items, expected, n_intervals, n_unknown):
        def invoke(check):
            answer = outer.verify_observation_lifetimes(copy.deepcopy(items), copy.deepcopy(plan), check,
                                                       expected_observations=expected)
            return result_counts(answer, n_intervals, n_unknown)
        return invoke

    exercise("valid-all-576-observation-lifetimes", observation_call(processes, folders, 576, 0),
             detail="24 cells x AA/AB x 6 balanced pairs x 2 positions; all actual child roles")
    # Cell 06 is TCP Memory GET. Stretch only its initial service's tail;
    # the two measured driver lifetimes are still disjoint and unchanged.
    previous = "cells/06/aa/pair-0-0-candidate"
    following = "cells/06/aa/pair-0-1-baseline"
    corrupted = copy.deepcopy(processes)
    next_start = corrupted[following + "/server-initial"]["started_at"]
    assert corrupted[previous + "/measurement"]["ended_at"] < corrupted[following + "/measurement"]["started_at"]
    corrupted[previous + "/server-initial"]["ended_at"] = (
        dt.datetime.fromisoformat(next_start) + dt.timedelta(milliseconds=1)).isoformat()
    exercise("previous-service-tail-crosses-next-observation", observation_call(corrupted, folders, 576, 0),
             reject=r"overlap|lifetime|order|sequen|observation|tail",
             detail="all measured windows stay disjoint; only prior service tail changed")

    equal = copy.deepcopy(processes)
    equal[previous + "/server-initial"]["ended_at"] = next_start
    exercise("valid-adjacent-observation-equal-endpoints", observation_call(equal, folders, 576, 0),
             detail="prior actual service end equals next actual launch; no invented positive gap")

    # Cell 02 is EmbeddedCommands Write GET. Its read-only replay can outlive
    # the next measurement even when both measured intervals remain unchanged.
    previous = "cells/02/aa/pair-0-0-candidate"
    following = "cells/02/aa/pair-0-1-baseline"
    corrupted = copy.deepcopy(processes)
    next_start = corrupted[following + "/measurement"]["started_at"]
    assert corrupted[previous + "/measurement"]["ended_at"] < next_start
    corrupted[previous + "/reopen-driver"]["ended_at"] = (
        dt.datetime.fromisoformat(next_start) + dt.timedelta(milliseconds=1)).isoformat()
    exercise("previous-embedded-reopen-tail-crosses-next-observation", observation_call(corrupted, folders, 576, 0),
             reject=r"overlap|lifetime|order|sequen|observation|tail",
             detail="one replay tail changed; the timed windows themselves remain disjoint")

    partial = copy.deepcopy(processes)
    del partial[folders[0] + "/measurement"]["ended_at"]
    exercise("missing-UTC-is-explicit-unknown", observation_call(partial, folders, 575, 1),
             detail="no fabricated zero duration or complete observation when a child lacks UTC end")
    partial = {name: value for name, value in processes.items()
               if not (name == folders[0] or name.startswith(folders[0] + "/"))}
    exercise("expected-observation-missing-is-explicit-unknown", observation_call(partial, folders, 575, 1),
             detail="declared-present observation has no parsed actual child process")
    exercise("empty-failed-prefix-is-unknown", observation_call({}, [folders[0]], 0, 1),
             detail="failed prefix gets no zero-sized fabricated lifetime")
    first_only = {name: value for name, value in processes.items() if name.startswith(folders[0] + "/")}
    exercise("provided-only-prefix-no-fabricated-absent-observations", observation_call(first_only, None, 1, 0),
             detail="without an expected roster this guard proves only the supplied interval, not artifact completion")
    return rows, {"observation_count": len(folders), "process_count": len(processes),
                  "cell_count": len(plan["cells_in_order"]), "pairs_per_phase": len(PAIR_ORDER)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--functional", type=Path, required=True)
    parser.add_argument("--functional-sha", required=True)
    parser.add_argument("--outer", type=Path, required=True)
    parser.add_argument("--outer-sha", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    report = dict(schema="session-g.ts-hot.lifetime-guard-models.v1",
                  author="/root/twa_capacity_closeout", authored_producer=True, authored_reader=False,
                  at_utc=dt.datetime.now(dt.timezone.utc).isoformat(), model_source=identity(Path(__file__)),
                  real_artifact_read=False, product_executed=False, benchmark_executed=False,
                  repeated_old_models=False, first_output_is_exclusive=True, passed=False)
    try:
        functional, fp = load_reader(args.functional, args.functional_sha)
        outer, op = load_reader(args.outer, args.outer_sha)
        report["readers"] = {"functional": fp, "outer": op}
        report["models"], report["synthetic_fixture"] = run_models(functional, outer)
        report["model_count"] = len(report["models"])
        report["guard_check_count"] = sum(row["guard_checks"] for row in report["models"])
        report["failed_models"] = [row["name"] for row in report["models"] if not row["passed"]]
        report["passed"] = not report["failed_models"]
    except Exception as error:
        report["setup_error"] = type(error).__name__ + ": " + str(error)
    report["finished_at_utc"] = dt.datetime.now(dt.timezone.utc).isoformat()
    with args.output.open("x") as stream:
        json.dump(report, stream, sort_keys=True, indent=2)
        stream.write("\n")
    print(json.dumps({"output": identity(args.output), "passed": report["passed"],
                      "models": report.get("model_count", 0), "failed": report.get("failed_models"),
                      "setup_error": report.get("setup_error")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
