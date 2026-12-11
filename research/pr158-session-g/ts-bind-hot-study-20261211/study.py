#!/usr/bin/env python3
"""Prospectively frozen 24-cell exact-source hot study; disabled until explicit review activation."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import sys
import time
import traceback

from common import (BASE, CANDIDATE, HERE, MEASUREMENT, command, contract, digest,
                    executable_stat, git, heavy_lock, load, require, source_receipt, utc, write)
from build import materialize_helpers


def authorized(repo):
    cfg = contract()
    gate = load(HERE / "authorization.json")
    require(gate.get("execution_enabled") is True, "hot24 execution is disabled; no build/service/measurement is authorized")
    require(gate["measurement_sha256"] == MEASUREMENT and gate["baseline"] == BASE and gate["candidate"] == CANDIDATE,
            "activation is bound to another measurement/source pair")
    require(gate["runtime_sources"] and len(gate["independent_reviews"]) >= 2, "missing frozen runtime or two actual reviews")
    require(len({x["reviewer"] for x in gate["independent_reviews"]}) >= 2, "review identities must differ")
    for path, expected in gate["runtime_sources"].items():
        require(digest(repo / path)["sha256"] == expected, "runtime source differs from reviewed freeze: " + path)
    for review in gate["independent_reviews"]:
        path = repo / review["path"]
        require(digest(path)["sha256"] == review["sha256"], "review body differs")
        body = load(path)
        require(body.get("blocking_findings") == [] and body.get("runtime_sources") == gate["runtime_sources"],
                "review does not accept exact runtime source set")
    require(gate["prerequisites"]["checked_correctness"]["job_id"] == 150159647084
            and gate["prerequisites"]["checked_correctness"]["product_sha"] == CANDIDATE
            and gate["prerequisites"]["checked_correctness"]["conclusion"] == "success", "checked correctness prerequisite absent")
    require(gate["prerequisites"]["caller_resource_review"]["audit_sha256"] ==
            "83a40f821c3d9103b8a331366ccd89160d88e1edf482eca0a57306e9e50fa8d3", "wrong independent resource audit")
    return cfg, gate


def affinity():
    available = sorted(os.sched_getaffinity(0))
    require(len(available) >= 4, "at least four allowed logical CPUs are required")
    topology, unique = {}, []
    for cpu in available:
        root = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        info = {name: (root / name).read_text().strip() if (root / name).exists() else None
                for name in ("physical_package_id", "core_id", "thread_siblings_list")}
        topology[str(cpu)] = info
        identity = (info["physical_package_id"], info["core_id"]) if info["core_id"] is not None else (cpu, cpu)
        if identity not in [x[0] for x in unique]:
            unique.append((identity, cpu))
    chosen = [x[1] for x in unique[:4]]
    chosen += [x for x in available if x not in chosen][:4 - len(chosen)]
    return dict(zip(("coordinator", "peer", "client", "controller"), ([x] for x in chosen), strict=True)), available, topology


def inventory(out):
    rows = []
    for path in sorted(out.rglob("*")):
        if path.is_file() and path.name != "inventory.json":
            rows.append(dict(path=str(path.relative_to(out)), **digest(path)))
    write(out / "inventory.json", dict(files=rows, generated_after_all_builds_services_and_measurements=True))


def run(args):
    repo, out, work = args.repo.resolve(), args.output.resolve(), args.work.resolve()
    cfg, gate = authorized(repo)
    require(not out.exists() and not work.exists() and not out.is_relative_to(repo)
            and not work.is_relative_to(repo) and out != work and not work.is_relative_to(out)
            and not out.is_relative_to(work), "use distinct new external output/work roots")
    require(not git(repo, "status", "--porcelain=v1", "--untracked-files=all"), "study checkout must be committed and clean")
    original_affinity = sorted(os.sched_getaffinity(0))
    roles, allowed, topology = affinity()
    out.mkdir(parents=True); work.mkdir(parents=True)
    state = dict(schema="pr158.g.ts-bind.hot24.v1", study_sha=git(repo, "rev-parse", "HEAD"),
                 study_tree=git(repo, "rev-parse", "HEAD^{tree}"), baseline=BASE, candidate=CANDIDATE,
                 measurement_sha256=MEASUREMENT, started_at=utc(), complete=False, adopt=False,
                 stages=[], skipped=[], uncompleted=[], status="preparing")
    write(out / "result.json", state)
    lock_context, lock_entered = None, False
    try:
        lock_context = heavy_lock(args.lock)
        fd, lock = lock_context.__enter__()
        lock_entered = True
        started = time.monotonic()
        deadline = started + cfg["measurement"]["budgets"]["overall_seconds"]
        env = os.environ | {"G_HOT_LOCK_FD": str(fd), "G_HOT_LOCK_PATH": lock["path"]}
        state["lock"] = lock
        write(out / "study-source.json", source_receipt(repo))
        write(out / "authorization.json", gate)
        write(out / "measurement-contract.json", cfg)
        write(out / "cpu-topology.json", dict(allowed=allowed, roles=roles, topology=topology,
              physical_host_exclusivity_claimed=False, kernel=list(os.uname()),
              runner={k: os.environ.get(k) for k in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "RUNNER_NAME", "RUNNER_OS", "RUNNER_ARCH")}))
        (out / "cpuinfo.txt").write_bytes(Path("/proc/cpuinfo").read_bytes())
        (out / "meminfo.before.txt").write_bytes(Path("/proc/meminfo").read_bytes())
        refs = sorted({BASE, CANDIDATE, cfg["products"]["old_failed_fixture_candidate"]}
                      | {v["commit"] for v in cfg["inheritance"].values()})
        for ref in refs:
            # One ordinary native Git fetch per exact required snapshot. No
            # compressed-source transport, archive reconstruction or lazy loop.
            try:
                git(repo, "cat-file", "-e", ref + "^{commit}")
            except Exception:
                command(["git", "fetch", "--no-tags", "origin", ref], repo, env, out / "fetch" / ref, 180,
                        inherited_fd=fd)
        command([sys.executable, str(HERE / "preflight.py"), "--repo", str(repo), "--output", str(out / "source-preflight.json")],
                repo, env, out / "source-preflight-command", 180, inherited_fd=fd)
        materialize_helpers(repo, work, out)
        for arm in ("baseline", "candidate"):
            remaining = deadline - time.monotonic()
            require(remaining > 0, "global deadline before required build")
            command([sys.executable, str(HERE / "build.py"), "--repo", str(repo), "--output", str(out),
                     "--work", str(work), "--arm", arm], repo, env, out / "commands" / ("build-" + arm),
                    min(4800, remaining), cpus=allowed, inherited_fd=fd)
            state["stages"].append(dict(name="build-" + arm, complete=True, kind="build"))
            write(out / "result.json", state)
        aliases = {}
        for arm in ("baseline", "candidate"):
            build = load(out / "builds" / arm / "manifest.json")
            for role, binary in build["binaries"].items():
                require(executable_stat(binary["path"]) == binary["execution_stat"], "built body changed")
                aliases[arm + "/" + role] = binary
        write(out / "actual-elf-index.json", dict(aliases=aliases,
              bodies={x["sha256"]: dict(path=x["retained_body"], bytes=x["bytes"]) for x in aliases.values()},
              unique_bodies=len({x["sha256"] for x in aliases.values()}), hash_completed_before_timing=True))
        query_path = "crates/nazo-state-server/src/timeseries_cluster/query.lua"
        baseline_query = git(repo, "show", BASE + ":" + query_path, raw=True)
        require(baseline_query == git(repo, "show", CANDIDATE + ":" + query_path, raw=True), "transport script changed")
        run_cfg = dict(affinity=roles, allowed_cpus=allowed, deadline_monotonic=deadline,
                       baseline=BASE, candidate=CANDIDATE, measurement_sha256=MEASUREMENT,
                       transport_source=dict(path=query_path, query_lua_sha256=hashlib.sha256(baseline_query).hexdigest(),
                                             bytes=len(baseline_query), equal_between_arms=True),
                       source_build_hashes_finished_at=utc(), no_more_builds=True)
        write(out / "run-config.json", run_cfg)
        os.sched_setaffinity(0, roles["controller"])

        def stage(name, action, *, cell=None, phase=None):
            duration = cfg["measurement"]["budgets"]["ordinary_per_comparison_stage_seconds"]
            remaining = deadline - time.monotonic()
            require(remaining > 0, "global deadline before next declared stage")
            argv = [sys.executable, str(HERE / "observe.py"), "--output", str(out), "--folder", name,
                    "--action", action]
            if cell is not None:
                argv += ["--cell", str(cell), "--phase", phase]
            try:
                command(argv, repo, env, out / "commands" / name, min(duration, remaining),
                        cpus=roles["controller"], inherited_fd=fd)
            except BaseException as error:
                state["stages"].append(dict(name=name, complete=False, error=repr(error)))
                write(out / "result.json", state)
                raise
            result = load(out / name / "result.json")
            require(result["complete"], "successful stage process lacks complete evidence")
            state["stages"].append(dict(name=name, complete=True, result_path=name + "/result.json",
                   comparison=result.get("comparison"), kind=action))
            write(out / "result.json", state)
            return result

        stage("untimed", "untimed")
        state["status"] = "measuring"
        state["timing_started_at"] = utc()
        write(out / "result.json", state)
        for index, cell in enumerate(cfg["measurement"]["cells_in_order"]):
            aa = stage(f"cells/{index:02d}/aa", "cell", cell=index, phase="aa")
            if aa["comparison"]["aa_stable"]:
                stage(f"cells/{index:02d}/ab", "cell", cell=index, phase="ab")
            else:
                value = dict(cell_index=index, cell=cell, phase="ab", status="skipped_own_aa_unstable_or_unknown",
                             exact_aa_path=f"cells/{index:02d}/aa/result.json", no_rerun=True, not_verified=True)
                write(out / f"cells/{index:02d}/ab-skipped.json", value)
                state["skipped"].append(value)
                write(out / "result.json", state)
        state.update(complete=True, finished_at=utc(), status="complete_with_inconclusive_cells" if state["skipped"] else "complete")
        # A completed experiment is not product acceptance. All adverse and
        # unknown metrics remain in their exact six-pair comparisons.
        write(out / "result.json", state)
    except BaseException as error:
        state.update(error=repr(error), finished_at=utc(), status="failed_prefix_preserved", complete=False)
        (out / "failure.log").write_text(traceback.format_exc())
        raise
    finally:
        os.sched_setaffinity(0, original_affinity)
        completed = {x["name"] for x in state["stages"] if x.get("complete")}
        skipped = {f"cells/{x['cell_index']:02d}/ab" for x in state["skipped"]}
        declared = ["build-baseline", "build-candidate", "untimed"] + [f"cells/{i:02d}/{p}" for i in range(24) for p in ("aa", "ab")]
        state["uncompleted"] = [x for x in declared if x not in completed | skipped]
        state["adopt"] = False
        write(out / "result.json", state)
        try:
            inventory(out)
        finally:
            if lock_entered:
                lock_context.__exit__(None, None, None)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--lock", type=Path, required=True)
    parser.add_argument("--execute", action="store_true", help="also requires independently reviewed enabled authorization.json")
    args = parser.parse_args()
    require(args.execute, "no implicit execution; use preflight.py for static checks")
    run(args)
