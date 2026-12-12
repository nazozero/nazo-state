#!/usr/bin/env python3
"""Run the unchanged original RNG contract on the validated normal service."""
import sys
sys.dont_write_bytecode = True

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import tempfile
import traceback

from contract import helper_check, identity, source_check, source_pins
from evidence import Evidence
from owned import require, save


def worker(args):
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    sys.path.insert(0, str(args.repo.resolve() / "tools/redis_compat"))
    import lua_random
    import wire
    require(Path(lua_random.__file__).resolve() == args.repo.resolve() / "tools/redis_compat/lua_random.py",
            "RNG worker imported a foreign scenario")
    require(Path(wire.__file__).resolve() == args.repo.resolve() / "tools/redis_compat/wire.py",
            "RNG worker imported a foreign transport")
    logs = []
    original_temporary = lua_random.TemporaryDirectory

    class RetainedLogs(original_temporary):
        def cleanup(self):
            # ExitStack's LIFO order has already stopped/waited the native
            # service and closed its log. Preserve log bytes before the
            # original TemporaryDirectory cleanup removes its data directory.
            directory = Path(self.name)
            if directory.is_dir():
                destination = output / ("server-logs-" + str(len(logs)))
                destination.mkdir()
                copied = {}
                for path in sorted(directory.glob("*.log")):
                    target = destination / path.name
                    shutil.copy2(path, target)
                    require(identity(path) == identity(target), "native log copy changed")
                    copied[path.name] = identity(target)
                logs.append({"original_temporary_directory": self.name,
                             "retained_directory": destination.name, "logs": copied})
            super().cleanup()

    lua_random.TemporaryDirectory = RetainedLogs
    result = {"mode": args.mode, "complete": False, "canonical_rows": None,
              "canonical_rows_returned": False, "wire_observations": [], "server_logs": logs,
              "scenario": identity(Path(lua_random.__file__)), "transport": identity(Path(wire.__file__)),
              "original_run_and_transport_source_unchanged": True,
              "observation_adapter": "Existing wire.recording(); TemporaryDirectory post-stop log retention only"}
    error = None
    with wire.recording() as observations:
        try:
            rows = lua_random.run(str(args.binary.resolve()), None if args.mode == "memory" else "sync-group")
            result["canonical_rows"] = rows
            result["canonical_rows_returned"] = True
            require(len(rows) == 118 and [sum(row[0] == p for row in rows) for p in (2, 3)] == [59, 59],
                    "original RNG contract returned an unexpected row count")
            result["complete"] = True
        except BaseException as caught:
            error = caught
            result["failure"] = {"type": type(caught).__name__, "message": str(caught),
                                 "traceback": traceback.format_exc()}
        finally:
            result["wire_observations"] = observations
            result["wire_observation_count"] = len(observations)
            result["canonical_row_count"] = len(result["canonical_rows"]) if result["canonical_rows_returned"] else None
            save(output / "result.json", result)
            lua_random.TemporaryDirectory = original_temporary
    if error is not None:
        raise error
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", action="store_true")
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--harness", type=Path)
    parser.add_argument("--normal", type=Path)
    parser.add_argument("--role", choices=("parent", "native"))
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--mode", choices=("memory", "sync-group"))
    args = parser.parse_args()
    if args.worker:
        require(args.binary is not None and args.mode is not None, "incomplete fixed worker invocation")
        return worker(args)
    require(args.harness is not None and args.normal is not None and args.role is not None, "missing supervisor arguments")
    repo, harness, normal, output = (getattr(args, name).resolve() for name in ("repo", "harness", "normal", "output"))
    evidence = Evidence(output, args.role, "normal-rng", 20 * 60)
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    os.environ["NAZO_NETWORK_IO"] = "epoll"
    try:
        evidence.record["helper"] = helper_check(harness)
        evidence.record["source_before"] = source_check(repo, args.role)
        evidence.stage("manifest-before", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        ci_path = normal / "ci-execution.json"
        ci = json.loads(ci_path.read_text())
        require(ci["complete"] is True and ci["build_artifacts_quiescent"] is True
                and ci["cleanup"]["nested_cleanup_proven"] is True and ci["exit_code"] == 0,
                "normal builder has not completed with its own nested-group cleanup proof")
        pins = source_pins()
        normal_helper = harness / pins["normal_helper_prefix"]
        spec = importlib.util.spec_from_file_location("frozen_normal_common", normal_helper / "common.py")
        common = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(common)
        manifest_path = normal / "build/manifest.json"
        require(identity(manifest_path)["sha256"] == ci["manifest_sha256"], "normal manifest changed after CI wrapper")
        manifest = common.check_manifest(manifest_path)
        expected = pins["arms"][args.role]
        require(manifest["base"]["source"]["head"] == expected["commit"]
                and manifest["base"]["source"]["head_tree"] == expected["tree"], "normal service source differs")
        binary = Path(manifest["binaries"]["server"]["path"]).resolve(strict=True)
        require(binary == normal / "build/server", "normal service path differs from the actual normal output")
        binary_identity = identity(binary)
        require(binary_identity == {key: manifest["binaries"]["server"][key] for key in ("bytes", "sha256")},
                "normal server ELF identity differs")
        evidence.record["normal"] = {"ci_receipt": identity(ci_path), "manifest": identity(manifest_path),
            "builder_kind": manifest["builder_kind"], "source": manifest["base"]["source"],
            "feature_contract": manifest["feature_contract"], "server": {"path": str(binary), **binary_identity},
            "normal_profile": manifest["base"]["checked_in_release_profile"],
            "five_driver_six_elf_recipe_retained": True,
            "elf_body_location": "Unchanged normal builder archive; no duplicate server body in this RNG archive"}
        evidence.record["modes"] = []
        for mode in ("memory", "sync-group"):
            private = evidence.private / ("rng-" + mode)
            try:
                evidence.stage("rng-" + mode, [sys.executable, str(Path(__file__).resolve()), "--worker",
                    "--repo", str(repo), "--output", str(private / "result"), "--binary", str(binary), "--mode", mode],
                    repo, 8 * 60)
            except BaseException as error:
                evidence.failure("rng-" + mode, error)
            if evidence.quiescent() and (private / "result/result.json").is_file():
                result = json.loads((private / "result/result.json").read_text())
                evidence.record["modes"].append(result)
                evidence.checkpoint()
            if evidence.interrupted or not evidence.quiescent():
                break
        require(evidence.quiescent(), "cannot inspect the normal service while owned cleanup is uncertain")
        require(identity(binary) == binary_identity, "normal service changed during original RNG executions")
        evidence.record["source_after"] = source_check(repo, args.role)
        require(evidence.record["source_before"] == evidence.record["source_after"], "source changed during original RNG")
        evidence.stage("manifest-after", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        rows = evidence.record["modes"]
        require([row["mode"] for row in rows] == ["memory", "sync-group"] and all(row["complete"] for row in rows),
                "both original RNG modes did not finish")
        require([row["canonical_row_count"] for row in rows] == [118, 118], "actual original RNG row counts differ")
        evidence.record["canonical_observations"] = 236
        evidence.record["reference_scope"] = "Exact ordered original scenario common/candidate comparison; no new Redis reference substituted"
        evidence.record["contracts_validated"] = True
    except BaseException as error:
        evidence.failure("rng-gate", error)
        if evidence.quiescent():
            try:
                evidence.record["source_after_failure"] = source_check(repo, args.role)
            except BaseException as source_error:
                evidence.failure("source-after-failure", source_error)
    return evidence.finish()


if __name__ == "__main__":
    raise SystemExit(main())
