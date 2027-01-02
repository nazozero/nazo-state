"""Run independent service checks. Native checks run without Redis."""
import argparse
from contextlib import ExitStack
from dataclasses import dataclass
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


HERE = Path(__file__).resolve().parent


@dataclass
class Suite:
    name: str
    command: list
    reports: tuple = ()
    stdout: Path | None = None
    stderr: Path | None = None


def suites(args):
    out = args.output
    redis = ("--redis-server", args.redis_server)
    candidate = ("--candidate", args.nazo_server)
    redis_candidate = (*redis, *candidate)
    service = ("--nazo-server", args.nazo_server)
    redis_service = (*redis, *service)
    modules = (*redis, "--modules", args.modules)
    modules_candidate = (*modules, *candidate)
    modules_service = (*modules, *service)
    python = [sys.executable, "-B"]

    def check(script, *options, name=None, output=None, log=None, stderr=False, cache=False):
        name = name or script.replace("_", "-")
        command = [*python, HERE / (script + ".py"), *options]
        reports = []
        if cache:
            reference = out / (name + "-reference.json")
            command.extend(["--reference-cache", reference])
            reports.append(reference)
        if output:
            reports.append(out / output)
            command.extend(["--output", out / output])
        return Suite(name, command, tuple(reports), out / log if log else None,
                     out / (name + ".stderr.log") if stderr else None)

    if args.group == "native":
        yield Suite("unit", [*python, "-m", "unittest", "discover", "-s", HERE, "-p", "test_*.py"])
        audit = out / "rust-dependencies.json"
        yield Suite("dependencies", [*python, HERE.parent / "check_rust_dependencies.py", "--output", audit], (audit,))
        yield check("command_cases", *service, log="command-cases.jsonl")
        for script in ("native_persistence_boundary", "cluster_asm_boundary"):
            name = script.replace("_", "-")
            yield check(script, *service, output=name + "-observations.jsonl", log=name + ".jsonl")
        return
    if args.group == "clients":
        yield check("clients", *modules_candidate, output="clients.json")
        yield check("cluster", "--reference", args.redis_server, "--cli", args.redis_cli, *candidate,
                    "--failover", log="cluster.json", stderr=True)
        return

    for script in ("acl", "client"):
        yield check(script + "_cases", "--reference", args.redis_server, *candidate, log=script + ".jsonl")
    yield check("diagnostics_families", *modules_candidate, cache=True, output="diagnostics-families.jsonl")
    yield check("double_format", *redis_candidate, log="double-format.jsonl")
    yield check("client_replies", *redis_candidate, log="client-replies.jsonl", stderr=True)
    yield check("pubsub", *redis_service, output="pubsub-observations.jsonl", log="pubsub.jsonl", stderr=True)
    events = out / "replication-offset-events.jsonl"
    offsets = check("replication_offsets", *redis_service, "--events", events,
                    output="replication-offset-observations.jsonl", log="replication-offsets.jsonl", stderr=True)
    offsets.reports += (events,)
    yield offsets

    for script, options, stem in (
        ("cluster_migration", modules_service, "cluster-migration"),
        ("rdb_collections", modules_service, "rdb-collection"),
        ("bitmap_native", redis_service, "bitmap-native"),
        ("bitmap_rdb", redis_service, "bitmap-rdb"),
        ("json_typed", modules_service, "json-typed"),
        ("rdb_json", modules_service, "json-rdb"),
        ("tracking_expiry", redis_service, "tracking-expiry"),
        ("search_indexed_expiry", modules_candidate, "search-indexed-expiry"),
    ):
        log = "rdb-collections" if script == "rdb_collections" else stem
        yield check(script, *options, output=stem + "-observations.jsonl", log=log + ".jsonl")

    yield check("client_pause", *redis_service, log="client-pause.jsonl")
    yield check("geo_cases", *redis_candidate, log="geo.jsonl")
    yield check("debug_cases", "--reference", args.redis_server, *candidate, log="debug.jsonl")
    yield check("regex_cases", *redis_candidate, "--samples", "400", log="regex.jsonl")
    for script in ("search_order", "search_cursors", "search_flush", "search_sort"):
        yield check(script, *modules_candidate, log=script.replace("_", "-") + ".jsonl")
    yield check("search_sort_cases", *modules_service, output="search-sort-cases.jsonl")
    yield check("suggestions", *modules_candidate, "--watch", log="suggestions.jsonl")
    yield check("streams", *redis_service, log="streams.jsonl")
    yield check("database_swap", *modules_service, "--search", output="database-observations.jsonl", log="database-swap.jsonl")
    for script in ("stream_rdb", "stream_idmp", "stream_capacity"):
        yield check(script, *redis_service, log=script.replace("_", "-") + ".jsonl")
    for script in ("timeseries", "probabilistic"):
        yield check(script, *modules_service, log=script + ".jsonl")
    yield check("probabilistic_rdb", *modules_service, output="probabilistic-rdb-observations.jsonl", log="probabilistic-rdb.jsonl")
    yield check("search_replication", *modules_candidate, output="search-replication-observations.jsonl", log="search-replication.jsonl")
    yield check("search_cursor_loading", *modules_candidate, log="search-cursor-loading.jsonl")
    yield check("hash_expiry", *modules_service, log="hash-expiry.jsonl")
    for script in ("set_expiry", "subkey_rdb", "hash_import"):
        yield check(script, *redis_service, log=script.replace("_", "-") + ".jsonl")
    yield check("blocking_collections", *modules, "--nazo", args.nazo_server, output="blocking-collections.jsonl")
    yield check("replica", "--redis", args.redis_server, *candidate, log="replica.json")
    yield check("topology", *redis, "--redis-cli", args.redis_cli, *candidate, output="topology.json")

    yield check("list_moves", *modules_service, output="list-moves.jsonl")
    yield check("list_lookup_expiry", *redis_service, output="list-lookup-expiry.jsonl")
    for script in ("config_transactions", "search_query_lexer", "search_token_origins"):
        yield check(script, *modules_candidate, output=script.replace("_", "-") + ".jsonl")
    for script in ("search_expansion_order", "search_vector_scores"):
        yield check(script, *modules_service, cache=True, output=script.replace("_", "-") + ".jsonl")
    for script in ("search_parameters", "search_field_scope", "search_json_vectors"):
        yield check(script, *modules_candidate, output=script.replace("_", "-") + ".jsonl")
    yield check("search_vector_nonfinite_order", *modules_service, "--scope", "finite", output="vector-finite-controls.jsonl")
    yield check("search_cluster_catalog", *modules_service, name="search-catalog", cache=True, output="search-catalog.jsonl")
    yield check("search_cluster_catalog", *modules_service, "--replication-only", name="search-catalog-replication",
                cache=True, output="search-catalog-replication.jsonl")
    yield check("search_query_boundaries", *modules_candidate, output="search-query-boundaries.jsonl")
    for kind, flags in (("query", ()), ("vector", ("--vectors-only",)),
                        ("aggregates", ("--aggregates-only",)), ("topology", ("--topology-only",))):
        name = "search-cluster-" + kind
        yield check("search_cluster_query", *flags, *modules_service, name=name, cache=True, output=name + ".jsonl")
    for mode, flags in (("reference", ()), ("memory", service), ("sync", (*service, "--mode", "sync", "--protocol", "3"))):
        name = "search-catalog-timeout-" + mode
        yield check("search_cluster_catalog_timeout", *modules, *flags, name=name, output=name + ".jsonl")
    yield check("search_geoshape_state", *modules_candidate, output="search-geoshape-state.jsonl")
    yield check("search_schema_rdb", *modules_service, "--geo", output="search-geo-rdb.jsonl")
    for script in ("cluster_slots", "cluster_slot_controls"):
        yield check(script, *modules_service, output=script.replace("_", "-") + ".jsonl")
    reports = ("inventory.jsonl", "observations.jsonl", "flow-observations.jsonl", "flows.json",
               "coverage.jsonl", "failures.json", "summary.json")
    yield Suite("matrix", [*python, HERE / "matrix.py", *modules, "--redis-cli", args.redis_cli,
                           "--redis-source", args.redis_source, "--nazo", args.nazo_server, "--output", out],
                tuple(out / report for report in reports))


def validate(path):
    with path.open() as stream:
        if path.suffix == ".jsonl":
            if not path.stat().st_size:
                raise ValueError(f"empty receipt: {path}")
            for line in stream:
                json.loads(line)
        else:
            json.load(stream)


def run(suite):
    # Reject stale reports on local reruns. Reference caches are also inputs.
    previous = {path: path.stat().st_mtime_ns for path in suite.reports
                if path.exists() and not path.name.endswith("-reference.json")}
    with ExitStack() as stack:
        stdout = stack.enter_context(suite.stdout.open("wb")) if suite.stdout else None
        stderr = stack.enter_context(suite.stderr.open("wb")) if suite.stderr else None
        # Some assertions exercise the protocol while checking the reply.
        result = subprocess.run(suite.command, stdout=stdout, stderr=stderr,
                                env=os.environ | {"PYTHONOPTIMIZE": "0"})
    for path, stream in ((suite.stdout, sys.stdout), (suite.stderr, sys.stderr)):
        if path:
            with path.open("rb") as log:
                shutil.copyfileobj(log, stream.buffer)
            stream.flush()
    result.check_returncode()
    for report in suite.reports:
        if report.stat().st_mtime_ns == previous.get(report):
            raise ValueError(f"unchanged receipt: {report}")
        validate(report)
    if suite.stdout:
        validate(suite.stdout)


def run_all(selected):
    failures = []
    for suite in selected:
        print(f"::group::{suite.name}", flush=True)
        try:
            run(suite)
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            failures.append(suite.name)
            print(f"{suite.name}: {error}", file=sys.stderr, flush=True)
        finally:
            print("::endgroup::", flush=True)
    if failures:
        raise SystemExit("Failed checks: " + ", ".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("group", choices=("native", "clients", "differential"))
    for option in ("redis-server", "redis-cli", "modules", "redis-source", "nazo-server"):
        parser.add_argument("--" + option, type=lambda value: Path(value).resolve())
    parser.add_argument("--output", type=Path, default=Path("receipts"))
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--only", nargs="+", action="extend", help="run named checks in plan order")
    args = parser.parse_args()
    plan = list(suites(args))
    names = {suite.name for suite in plan}
    if len(names) != len(plan):
        parser.error("duplicate suite name")
    if args.list:
        print("\n".join(suite.name for suite in plan))
        return
    if args.only:
        unknown = set(args.only) - names
        if unknown:
            parser.error(f"unknown checks: {sorted(unknown)}")
        plan = [suite for suite in plan if suite.name in args.only]
    for suite in plan:
        for flag, value in zip(suite.command, suite.command[1:]):
            if value is None:
                parser.error(f"{flag} is required for {suite.name}")
    args.output.mkdir(parents=True, exist_ok=True)
    run_all(plan)


if __name__ == "__main__":
    main()
