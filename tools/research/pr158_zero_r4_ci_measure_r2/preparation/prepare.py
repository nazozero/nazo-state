#!/usr/bin/env python3
"""Prepare NEW Zero R4 measurement R2 sources. Never execute a product or benchmark.

This script reads fixed public Git text and a separately executed, root-pinned
normal-artifact audit. It does not recover the unavailable R1 local receipts.
No source module is imported; Python files are only parsed with ast.parse.
"""
import argparse
import ast
import base64
import copy
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import random
import re
import urllib.error
import urllib.request

LOCK_SHA = "34e3ff2f0c01e564ea3ae92a28b12b9685f68d87922490eb6e7c58ce338ca814"
REPO = "nazozero/nazo-state"
NEW_SCHEMA = "pr158-zero-r4-recovery-source-preparation-r2"
MAX_JSON_BYTES = 8 * 1024 * 1024


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def pin(data):
    return {"bytes": len(data), "sha256": digest(data)}


def encode(value):
    return (json.dumps(value, indent=2, sort_keys=True) + "\n").encode("utf-8")


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key: " + str(key))
        result[key] = value
    return result


def invalid_constant(value):
    raise ValueError("non-JSON number: " + value)


def decode(data):
    require(len(data) <= MAX_JSON_BYTES, "JSON exceeds preparation limit")
    return json.loads(data.decode("utf-8"), object_pairs_hook=unique,
                      parse_constant=invalid_constant)


def relative(name):
    require(isinstance(name, str) and name and "\\" not in name, "bad relative path")
    path = PurePosixPath(name)
    require(not path.is_absolute() and all(p not in ("", ".", "..") for p in name.split("/")),
            "unsafe relative path: " + name)
    return path


def check_pin(data, expected, label):
    require(digest(data) == expected["sha256"], label + ": SHA256 mismatch")
    if "bytes" in expected:
        require(len(data) == expected["bytes"], label + ": byte length mismatch")


def replace_exact(text, changes, label, single=False):
    for before, after in changes:
        count = text.count(before)
        require(count == 1 if single else count > 0, label + ": replacement mismatch")
        text = text.replace(before, after)
    return text


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


OPENER = urllib.request.build_opener(NoRedirect)


def request(url, limit, token=False):
    headers = {"User-Agent": "pr158-source-recovery-only-r2"}
    if token:
        value = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
        if value:
            headers["Authorization"] = "Bearer " + value
    req = urllib.request.Request(url, headers=headers)
    with OPENER.open(req, timeout=60) as response:
        require(response.geturl() == url, "unexpected source redirect")
        data = response.read(limit + 1)
    require(len(data) <= limit, "source response exceeds declared size")
    return data


def fetch_blob(blob, expected):
    require(re.fullmatch("[0-9a-f]{40}", blob), "invalid Git blob")
    url = "https://api.github.com/repos/" + REPO + "/git/blobs/" + blob
    row = decode(request(url, max(16384, expected["bytes"] * 2 + 16384), True))
    require(row.get("sha") == blob and row.get("encoding") == "base64",
            "Git blob response identity differs")
    content = base64.b64decode("".join(row["content"].split()), validate=True)
    header = ("blob " + str(len(content)) + "\0").encode("ascii")
    require(hashlib.sha1(header + content).hexdigest() == blob, "Git blob SHA1 mismatch")
    check_pin(content, expected, blob)
    return content


def fetch_public(commit, directory, name, expected):
    require(re.fullmatch("[0-9a-f]{40}", commit), "source ref must be a full commit")
    path = relative(directory + "/" + name).as_posix()
    url = "https://raw.githubusercontent.com/" + REPO + "/" + commit + "/" + path
    data = request(url, expected["bytes"])
    check_pin(data, expected, path)
    return data


def save(path, value):
    pending = path.with_name(path.name + ".pending")
    pending.write_bytes(encode(value))
    pending.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit", required=True, type=Path)
    parser.add_argument("--audit-sha256", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--source-cache", type=Path)
    args = parser.parse_args()
    require(re.fullmatch("[0-9a-f]{64}", args.audit_sha256), "need root-pinned actual audit SHA256")
    here = Path(__file__).resolve().parent
    lock_data = (here / "source-lock.json").read_bytes()
    require(digest(lock_data) == LOCK_SHA, "source lock changed")
    lock = decode(lock_data)
    require(lock["schema"] == "pr158-zero-r4-new-recovery-source-lock-r2"
            and lock["repository"] == REPO, "source lock schema differs")
    out = args.output.absolute()
    require(not out.exists() and not out.is_symlink(), "output must be new")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.mkdir()
    out = out.resolve()
    report_path = out.with_name(out.name + ".preparation.json")
    report = dict(schema=NEW_SCHEMA, complete=False, error=None, stage="audit",
                  product_runs=0, cargo_runs=0, benchmark_runs=0, source_module_imports=0,
                  original_r1_receipts_reconstructed=False,
                  output_directory=str(out), fetched_sources={})
    cache = args.source_cache.resolve() if args.source_cache else None

    def put(name, data):
        target = out / relative(name)
        target.parent.mkdir(parents=True, exist_ok=True)
        require(not target.exists(), "duplicate generated file: " + name)
        target.write_bytes(data)

    def source(kind, name, spec, group=None):
        cache_name = kind + "/" + name
        cached = cache / relative(cache_name) if cache else None
        if cached is not None and cached.is_file():
            require(not cached.is_symlink(), "source cache symlink")
            data = cached.read_bytes()
            check_pin(data, spec, cache_name)
            origin = "provided cache; exact SHA verified"
        elif kind == "overlay":
            data = fetch_blob(spec["blob"], spec)
            origin = "fixed Git blob"
        else:
            data = fetch_public(group["commit"], group["directory"], name, spec)
            origin = "fixed public commit/path"
        data.decode("utf-8")
        report["fetched_sources"][cache_name] = dict(**pin(data), origin=origin)
        return data

    try:
        audit_path = args.audit.resolve(strict=True)
        require(audit_path.is_file() and not args.audit.is_symlink(), "audit must be a regular file")
        audit_data = audit_path.read_bytes()
        require(digest(audit_data) == args.audit_sha256, "actual audit SHA changed")
        audit = decode(audit_data)
        require(audit.get("schema") == lock["audit"]["schema"] and audit.get("complete") is True,
                "actual normal audit is incomplete or incompatible")
        group = audit["groups"][lock["audit"]["group"]]
        require(group.get("complete") is True and group.get("equal_normal_feature_closure") is True,
                "normal pair closure is incomplete or unequal")
        require(set(group["roles"]) == set(lock["products"]), "audit roles differ")
        put("evidence/normal-audit-review.json", audit_data)
        evidence = {}
        body_sets = {}
        for role, contract in lock["products"].items():
            row = group["roles"][role]
            require(row.get("complete") is True, role + ": audit not complete")
            require(row["directory"] == lock["audit"]["directories"][role],
                    role + ": unexpected evidence directory")
            folder = audit_path.parent / relative(row["directory"])
            require(folder.resolve().is_relative_to(audit_path.parent), "evidence escapes audit root")
            expected_fields = dict(source=contract["source"], tree=contract["tree"],
                                   harness=contract["harness"], run_id=contract["run_id"],
                                   artifact_id=lock["artifact_bindings"][role]["artifact_id"],
                                   name=contract["artifact"])
            require(all(row[key] == value for key, value in expected_fields.items()),
                    role + ": actual source/artifact metadata differs")
            bindings = lock["artifact_bindings"][role]
            for field, size, checksum in (
                ("zip", bindings["zip_bytes"], bindings["zip_sha256"]),
                ("archive", bindings["archive_bytes"], bindings["archive_sha256"])):
                require(row[field]["bytes"] == size and row[field]["sha256"] == checksum,
                        role + ": fixed " + field + " identity differs")
            require(row["manifest"]["sha256"] == bindings["manifest_sha256"]
                    and row["ordinary_manifest"]["sha256"] == bindings["ordinary_manifest_sha256"],
                    role + ": fixed normal manifest hashes differ")
            require(row["feature_contract"] and row["actual_rustc_commands"],
                    role + ": actual feature/rustc proof is absent")
            require(set(row["records"]) == set(lock["audit"]["files"]),
                    role + ": complete small-record identity map differs")
            files = {}
            for name in lock["audit"]["files"]:
                path = folder / relative(name)
                require(path.is_file() and not path.is_symlink(), "missing regular audit record: " + name)
                data = path.read_bytes()
                check_pin(data, row["records"][name], role + "/" + name)
                value = decode(data)
                files[name] = (data, value)
                put("evidence/" + role + "/" + name, data)
            for name, field in (("manifest.json", "manifest"),
                                ("controls-manifest.json", "ordinary_manifest"),
                                ("ci-execution.json", "ci")):
                check_pin(files[name][0], row[field], role + "/" + name)
            ci = files["ci-execution.json"][1]
            top = files["manifest.json"][1]
            controls = files["controls-manifest.json"][1]
            require(ci["complete"] is True and top["complete"] is True and controls["complete"] is True,
                    role + ": original normal build records not complete")
            require(ci["actual_head"] == contract["source"] and ci["actual_tree"] == contract["tree"]
                    and ci["harness_head"] == contract["harness"]
                    and ci["ci_wrapper_sha256"] == contract["ci_wrapper_sha256"],
                    role + ": original CI identity differs")
            require(top["builder_kind"] == contract["builder_kind"]
                    and top["base"]["source"]["head"] == contract["source"]
                    and top["base"]["source"]["head_tree"] == contract["tree"],
                    role + ": original full-build identity differs")
            require(set(top["binaries"]) == {"wire-driver", "commands-driver", "server"}
                    and set(controls["binaries"]) == {"native-driver", "wire-driver", "commands-driver", "server"},
                    role + ": original binary role keys differ")
            expected_bodies = {}
            for record in (top, controls):
                for binary in record["binaries"].values():
                    name = Path(binary["path"]).name
                    previous = expected_bodies.setdefault(name, binary["sha256"])
                    require(previous == binary["sha256"], role + ": shared ELF identities disagree")
            require(len(expected_bodies) == 6 and set(row["elf_bodies"]) == set(expected_bodies),
                    role + ": six actual ELF bodies are not all present")
            for name, expected_sha in expected_bodies.items():
                body = row["elf_bodies"][name]
                require(type(body["bytes"]) is int and body["bytes"] > 0
                        and body["sha256"] == expected_sha and body["magic_hex"] == "7f454c46",
                        role + ": actual ELF body differs: " + name)
            evidence[role] = dict(row=row, files=files)
            body_sets[role] = dict(lua_wire=top["binaries"]["wire-driver"]["sha256"],
                                   ordinary_wire=controls["binaries"]["wire-driver"]["sha256"],
                                   ordinary_native=controls["binaries"]["native-driver"]["sha256"])
        require(group["roles"]["parent"]["feature_contract"] == group["roles"]["zero"]["feature_contract"],
                "complete feature contract values differ")
        require(body_sets["parent"]["lua_wire"] == body_sets["zero"]["lua_wire"]
                and body_sets["parent"]["ordinary_wire"] == body_sets["zero"]["ordinary_wire"],
                "same-source wire controls differ within the fixed pair")
        report["normal_audit"] = dict(bytes=len(audit_data), sha256=args.audit_sha256,
                                     actual_readonly_audit_complete=True,
                                     original_r1_receipts_reused=False,
                                     native_ELF_equal=body_sets["parent"]["ordinary_native"] ==
                                                      body_sets["zero"]["ordinary_native"])
        report["stage"] = "fixed source acquisition"
        worker = {name: source("worker", name, row, lock["worker"])
                  for name, row in lock["worker"]["files"].items()}
        builder = {name: source("builder", name, row, lock["builder"])
                   for name, row in lock["builder"]["files"].items()}
        overlay = {name: source("overlay", name, row)
                   for name, row in lock["original_r1_overlay"].items()}
        for name, changes in lock["original_r1_executable_replacements"].items():
            reconstructed = replace_exact(worker[name].decode("utf-8"), changes, name).encode("utf-8")
            require(reconstructed == overlay[name], "preserved R1 executable differs from fixed derivation: " + name)
        for role, item in evidence.items():
            ci, top = item["files"]["ci-execution.json"][1], item["files"]["manifest.json"][1]
            for name in lock["builder"]["normal_files"]:
                require(ci["actual_source_pins"][name] == pin(builder[name])
                        and top["source_hashes"][name] == digest(builder[name]),
                        role + ": actual normal helper source differs: " + name)
        report["stage"] = "NEW R2 source generation"
        excluded = {"builder-sources.json", "plan.json", "measurement-sources.json",
                    *lock["original_r1_executable_replacements"]}
        unchanged = []
        for name, data in worker.items():
            if name not in excluded:
                put(name, data)
                unchanged.append(name)
        for name in lock["original_r1_executable_replacements"]:
            data = overlay[name]
            if name == "ci-measure.py":
                data = replace_exact(data.decode("utf-8"), lock["new_ci_identity_replacements"],
                                     name, single=True).encode("utf-8")
            put(name, data)
        for name in lock["builder"]["normal_files"]:
            put("builder/" + name, builder[name])
        for name in ("ci-build.py", "source-pins.json", "source-receipt.json"):
            put("builder-provenance/" + name, builder[name])
        write_json = lambda name, value: put(name, encode(value))
        write_json("builder-sources.json", {n: digest(builder[n]) for n in lock["builder"]["normal_files"]})
        write_json("products.json", lock["products"])
        plan = decode(worker["plan.json"])
        old_jobs, old_role_order = copy.deepcopy(plan["jobs"]), copy.deepcopy(plan["role_order"])
        plan.update(schema="pr158-zero-r4-default-measure-plan-r2",
                    roles={"p0": "parent", "c0": "zero", "p1": "parent"},
                    source_scope="NEW recovery R2: exact 5c45bdab / 54b5bb7d Zero R4 full default CGU1 pair; no Memory::put routing or stacked Worker/Completion/LRU/compiled-body changes.")
        require(plan["jobs"] == old_jobs and plan["role_order"] == old_role_order, "plan workload/order changed")
        write_json("plan.json", plan)
        metadata = decode(overlay["measurement-sources.json"])
        require(set(metadata["ordinary"]) == {"run.py", "summary.py", "service_launch.py", "driver.rs"}
                and set(metadata["lua"]) == {"run.py", "service_launch.py"}, "measurement identity keys differ")
        for family, entries in metadata.items():
            for name, expected_sha in entries.items():
                require(digest((out / family / name).read_bytes()) == expected_sha,
                        "measurement source identity differs: " + family + "/" + name)
        put("measurement-sources.json", overlay["measurement-sources.json"])

        def workflow_value(value):
            if isinstance(value, str):
                for before, after in lock["new_workflow_identity_replacements"]:
                    value = value.replace(before, after)
                return value
            if isinstance(value, list):
                return [workflow_value(v) for v in value]
            if isinstance(value, dict):
                return {k: workflow_value(v) for k, v in value.items()}
            return value
        workflow = workflow_value(decode(overlay["pr158-zero-r4-measure-r1.yml"]))
        downloads = [s for s in workflow["jobs"]["measure"]["steps"]
                     if s.get("uses") == "actions/download-artifact@v4"]
        require(len(downloads) == 2, "workflow artifact count differs")
        for step, role in zip(downloads, ("parent", "zero"), strict=True):
            require(step["with"]["name"] == lock["products"][role]["artifact"]
                    and step["with"]["run-id"] == lock["products"][role]["run_id"]
                    and step["with"]["path"] == "artifacts/" + role, "normal artifact workflow binding changed")
        write_json(lock["output"]["workflow"], workflow)
        orders = decode(worker["expected-orders.json"])
        counts = {}
        for job, item in plan["jobs"].items():
            rng = random.Random(item["parameters"]["seed"])
            mutable, actual = copy.deepcopy(item["cases"]), []
            for block in range(item["parameters"]["blocks"]):
                if item["family"] == "ordinary":
                    rng.shuffle(mutable)
                    cases = mutable
                else:
                    cases = rng.sample(item["cases"], len(item["cases"]))
                for case in cases:
                    for role in rng.sample(plan["role_order"], len(plan["role_order"])):
                        actual.append([block, role, *case] if item["family"] == "ordinary"
                                      else [block, role, case["id"]])
            require(actual == orders[job] and len(actual) == item["expected_cells"], "original case order changed: " + job)
            counts[job.replace("_", "-")] = len(actual)
        require(counts == lock["cell_counts"] and sum(counts.values()) == 1377, "original cell roster changed")
        tree = ast.parse((out / "ordinary/run.py").read_text())
        actual_keys = [ast.literal_eval(n.value.generators[0].iter)
                       for n in ast.walk(tree) if isinstance(n, ast.keyword) and n.arg == "harness_sha256"]
        require(actual_keys == [("run.py", "summary.py", "service_launch.py")], "ordinary runner identity output differs")
        verifier = ast.parse((out / "verify_ordinary.py").read_text())
        exclusions = []
        for node in ast.walk(verifier):
            if isinstance(node, ast.DictComp) and isinstance(node.key, ast.Name) and node.key.id == "key":
                gen = node.generators[0]
                if len(gen.ifs) == 1 and isinstance(gen.ifs[0], ast.Compare):
                    test = gen.ifs[0]
                    if isinstance(test.left, ast.Name) and test.left.id == "key" and len(test.ops) == 1 and isinstance(test.ops[0], ast.NotEq):
                        exclusions.append(ast.literal_eval(test.comparators[0]))
        require(exclusions == ["driver.rs"] and set(metadata["ordinary"]) - set(exclusions) == set(actual_keys[0]),
                "ordinary four-key/three-key exact contract differs")
        old_builder = decode(worker["builder-sources.json"])
        same_builder = [n for n in lock["builder"]["normal_files"] if digest(builder[n]) == old_builder[n]]
        require(len(same_builder) == 11, "original 11 unchanged builder/workload files differ")
        put("preparation/source-lock.json", lock_data)
        put("preparation/prepare.py", Path(__file__).read_bytes())
        put("PLAN.md", (here / "PLAN.md").read_bytes())
        write_json("recovery-boundary.json", dict(
            schema="pr158-zero-r4-new-recovery-boundary-r2",
            original_r1_unrecoverable_local_metadata=lock["original_r1_unrecoverable_local_metadata"],
            original_r1_output_anchors=lock["original_r1_anchors"],
            original_r1_publication_entries=63, original_r1_exact_full_reconstruction_claim=False,
            new_normal_audit=report["normal_audit"], measured_samples=0,
            runtime_scope="Only ci identity labels and workflow publication names change from recovered R1. Runtime importer and validators are not weakened or replaced.",
            source_recovery_only=True))
        parsed = []
        for path in sorted(out.rglob("*.py")):
            ast.parse(path.read_text())
            parsed.append(path.relative_to(out).as_posix())
        write_json("source-static-checks.json", dict(
            schema="pr158-zero-r4-new-recovery-static-checks-r2", parsed_without_import=parsed,
            source_module_imports=0, product_runs=0, cargo_runs=0, benchmark_runs=0,
            original_1377_orders_recomputed=counts, original_worker_byte_identical=unchanged,
            preserved_R1_overlay_byte_identical=["artifact_import.py", "lua/run.py", "verify_lua.py", "measurement-sources.json"],
            ci_identity_only_replacements=lock["new_ci_identity_replacements"],
            original_builder_unchanged_11=same_builder,
            ordinary_identity=dict(complete_keys=sorted(metadata["ordinary"]),
                                   runner_output_keys=list(actual_keys[0]), verifier_exclusion=exclusions)))
        require(audit_path.read_bytes() == audit_data, "actual audit changed during source preparation")
        for role, item in evidence.items():
            folder = audit_path.parent / lock["audit"]["directories"][role]
            for name, (data, _) in item["files"].items():
                require((folder / name).read_bytes() == data, "actual evidence changed during preparation")
        pins = {p.relative_to(out).as_posix(): pin(p.read_bytes()) for p in sorted(out.rglob("*")) if p.is_file()}
        write_json("source-pins.json", pins)
        write_json("artifact-pins.json", dict(schema="pr158-zero-r4-default-artifact-pins-r1",
                                             complete=True, source_pins_sha256=digest((out / "source-pins.json").read_bytes()),
                                             products=lock["artifact_bindings"]))
        receipt = dict(schema=lock["output"]["schema"], complete=True, source_only=True,
                       new_revision=True, actual_normal_audit_bound=report["normal_audit"],
                       files={p.relative_to(out).as_posix(): pin(p.read_bytes())
                              for p in sorted(out.rglob("*")) if p.is_file()},
                       source_pins=pin((out / "source-pins.json").read_bytes()),
                       original_r1_complete_receipt_reconstructed=False,
                       all_1377_original_order=True, verifier_predicates_unchanged=True,
                       performance_accepted=False, product_runs=0, cargo_runs=0, benchmark_runs=0)
        write_json("source-receipt.json", receipt)
        publication = dict(schema="pr158-zero-r4-new-recovery-publication-files-r2",
                           publication_manifest_self_destination=lock["output"]["package"] + "/publication-files.json",
                           source_files=[], actual_normal_audit_sha256=args.audit_sha256,
                           original_r1_publication_reconstructed=False)
        for path in sorted(out.rglob("*")):
            if path.is_file():
                name = path.relative_to(out).as_posix()
                publication["source_files"].append(dict(local_path=name,
                    destination=lock["output"]["package"] + "/" + name, **pin(path.read_bytes())))
        publication["source_files"].append(dict(local_path=lock["output"]["workflow"],
            destination=".github/workflows/" + lock["output"]["workflow"],
            **pin((out / lock["output"]["workflow"]).read_bytes())))
        write_json("publication-files.json", publication)
        report.update(complete=True, stage="complete",
                      source_receipt=pin((out / "source-receipt.json").read_bytes()),
                      source_pins=pin((out / "source-pins.json").read_bytes()),
                      publication=pin((out / "publication-files.json").read_bytes()),
                      publication_entries=len(publication["source_files"]), cell_counts=counts)
    except BaseException as error:
        report["error"] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        save(report_path, report)
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
