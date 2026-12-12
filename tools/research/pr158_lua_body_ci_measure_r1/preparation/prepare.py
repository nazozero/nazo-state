#!/usr/bin/env python3
"""Prepare Memory route and Lua compiled-body measurement sources from executed Zero R2.

This performs fixed public text reads, actual audit-record checks, AST parsing,
and source generation only. It never imports a measured module or starts a
product, Cargo, rustc, a benchmark, or a GitHub workflow.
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

LOCK_SHA = "d6f57b79e45624de0660adacf14dc35da1ef41db2339f999bc078f358a0dd719"
REPO = "nazozero/nazo-state"
NEW_SCHEMA = "pr158-memory-route-lua-body-source-preparation-r1"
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


def read_regular(path, expected, label):
    require(path.is_file() and not path.is_symlink(), label + ": not a regular file")
    data = path.read_bytes()
    check_pin(data, expected, label)
    return data


def check_audit(audit, audit_root, group_name, config, small_names):
    group = audit["groups"][group_name]
    candidate = config["candidate_role"]
    require(group["complete"] is True and group["equal_normal_feature_closure"] is True,
            group_name + ": incomplete or unequal normal pair")
    require(set(group["roles"]) == set(config["products"]), "normal audit roles differ")
    result, body_sets = {}, {}
    for role, contract in config["products"].items():
        row = group["roles"][role]
        spec = config["audit_evidence"][role]
        require(row["complete"] is True and row["directory"] == spec["directory"],
                role + ": actual normal directory/completion differs")
        expected = dict(source=contract["source"], tree=contract["tree"],
                        harness=contract["harness"], run_id=contract["run_id"],
                        artifact_id=config["artifact_bindings"][role]["artifact_id"],
                        name=contract["artifact"])
        require(all(row[k] == v for k, v in expected.items()), role + ": actual identity differs")
        bindings = config["artifact_bindings"][role]
        for field in ("zip", "archive"):
            require(row[field] == dict(bytes=bindings[field + "_bytes"],
                                       sha256=bindings[field + "_sha256"]),
                    role + ": fixed " + field + " differs")
        require(row["manifest"]["sha256"] == bindings["manifest_sha256"]
                and row["ordinary_manifest"]["sha256"] == bindings["ordinary_manifest_sha256"],
                role + ": normal manifest bindings differ")
        require(row["feature_contract"] and len(row["actual_rustc_commands"]) == 3,
                role + ": actual normal closure/raw rustc evidence absent")
        require(row["records"] == spec["records"] and set(row["records"]) == set(small_names),
                role + ": complete eight-record map differs")
        require(row["elf_bodies"] == spec["elf_bodies"], role + ": fixed actual ELF evidence differs")
        folder = audit_root / relative(row["directory"])
        require(folder.resolve().is_relative_to(audit_root), "audit folder escapes its root")
        files = {name: read_regular(folder / relative(name), row["records"][name], role + "/" + name)
                 for name in small_names}
        values = {name: decode(data) for name, data in files.items()}
        for name, field in (("manifest.json", "manifest"),
                            ("controls-manifest.json", "ordinary_manifest"),
                            ("ci-execution.json", "ci")):
            check_pin(files[name], row[field], role + "/" + name)
        ci, top, controls = (values[n] for n in
                            ("ci-execution.json", "manifest.json", "controls-manifest.json"))
        require(ci["complete"] is True and top["complete"] is True and controls["complete"] is True,
                role + ": original build incomplete")
        require(ci["actual_head"] == ci["expected_head"] == contract["source"]
                and ci["actual_tree"] == contract["tree"]
                and ci["harness_head"] == contract["harness"]
                and ci["ci_wrapper_sha256"] == contract["ci_wrapper_sha256"]
                and ci["schema"] == config["builder"]["ci_schema"],
                role + ": original CI identity/schema differs")
        require(top["builder_kind"] == contract["builder_kind"]
                and top["base"]["source"]["head"] == contract["source"]
                and top["base"]["source"]["head_tree"] == contract["tree"],
                role + ": original normal source differs")
        require(top["base"] == values["normal-build.json"]
                and top["base"]["normal_rustc_contract"] == values["normal-rustc-contract.json"]["commands"],
                role + ": retained normal/raw rustc record differs")
        require(set(top["binaries"]) == {"server", "wire-driver", "commands-driver"}
                and set(controls["binaries"]) == {"server", "native-driver", "wire-driver", "commands-driver"},
                role + ": original binary roster differs")
        expected_bodies = {}
        for record in (top, controls):
            for binary in record["binaries"].values():
                name = Path(binary["path"]).name
                identity = dict(bytes=binary["bytes"], sha256=binary["sha256"])
                require(expected_bodies.setdefault(name, identity) == identity,
                        role + ": shared binary identities disagree")
        require(len(expected_bodies) == 6 and set(row["elf_bodies"]) == set(expected_bodies),
                role + ": six actual ELF bodies are not all present")
        for name, identity in expected_bodies.items():
            body = row["elf_bodies"][name]
            require(type(body["bytes"]) is int and body["bytes"] > 0
                    and all(body[k] == v for k, v in identity.items())
                    and body["magic_hex"] == "7f454c46", role + ": ELF body differs: " + name)
        body_sets[role] = dict(lua_wire=top["binaries"]["wire-driver"]["sha256"],
                               ordinary_wire=controls["binaries"]["wire-driver"]["sha256"],
                               ordinary_native=controls["binaries"]["native-driver"]["sha256"])
        result[role] = dict(row=row, files=files, values=values, folder=folder)
    require(group["roles"]["parent"]["feature_contract"] == group["roles"][candidate]["feature_contract"],
            group_name + ": full normal closure values differ")
    require(body_sets["parent"]["lua_wire"] == body_sets[candidate]["lua_wire"]
            and body_sets["parent"]["ordinary_wire"] == body_sets[candidate]["ordinary_wire"],
            group_name + ": same-source wire ELF controls differ")
    return result, dict(ordinary_native_same_ELF=
                       body_sets["parent"]["ordinary_native"] == body_sets[candidate]["ordinary_native"],
                       lua_wire_same_ELF=True, ordinary_wire_same_ELF=True,
                       observed_bodies=body_sets)


def exact_orders(plan, orders, expected_counts):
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
        require(actual == orders[job] and len(actual) == item["expected_cells"],
                "original 1377 RNG/case order differs: " + job)
        counts[job] = len(actual)
    require(counts == expected_counts and sum(counts.values()) == 1377,
            "original six-panel roster differs")
    return counts


def ordinary_identity_proof(out, metadata):
    tree = ast.parse((out / "ordinary/run.py").read_text())
    actual_keys = [ast.literal_eval(n.value.generators[0].iter)
                   for n in ast.walk(tree) if isinstance(n, ast.keyword) and n.arg == "harness_sha256"]
    require(actual_keys == [("run.py", "summary.py", "service_launch.py")],
            "ordinary raw identity output differs")
    verifier = ast.parse((out / "verify_ordinary.py").read_text())
    exclusions = []
    for node in ast.walk(verifier):
        if isinstance(node, ast.DictComp) and isinstance(node.key, ast.Name) and node.key.id == "key":
            gen = node.generators[0]
            if len(gen.ifs) == 1 and isinstance(gen.ifs[0], ast.Compare):
                test = gen.ifs[0]
                if (isinstance(test.left, ast.Name) and test.left.id == "key"
                        and len(test.ops) == 1 and isinstance(test.ops[0], ast.NotEq)):
                    exclusions.append(ast.literal_eval(test.comparators[0]))
    require(exclusions == ["driver.rs"]
            and set(metadata["ordinary"]) == {"run.py", "summary.py", "service_launch.py", "driver.rs"}
            and set(metadata["ordinary"]) - set(exclusions) == set(actual_keys[0]),
            "ordinary four-source/three-output contract differs")
    return dict(complete_keys=sorted(metadata["ordinary"]),
                runner_keys=list(actual_keys[0]), verifier_exclusion=exclusions)


def prepare_group(out, name, config, lock, lock_data, base, builder,
                  audit_data, acquisition_data, evidence, body_controls, here):
    out.mkdir()
    def put(relative_name, data):
        target = out / relative(relative_name)
        target.parent.mkdir(parents=True, exist_ok=True)
        require(not target.exists(), "duplicate generated file: " + relative_name)
        target.write_bytes(data)
    def write(relative_name, value):
        put(relative_name, encode(value))

    old_workflow = "pr158-zero-r4-measure-r2.yml"
    special = {"plan.json", "measurement-sources.json", "builder-sources.json", old_workflow}
    unchanged, changed = [], {}
    for filename, data in base.items():
        if filename in special:
            continue
        if filename in config["identity_replacements"]:
            changes = config["identity_replacements"][filename]
            replacement = replace_exact(data.decode("utf-8"), changes, filename, single=True)
            inverse = replace_exact(replacement, [(b, a) for a, b in reversed(changes)],
                                    filename + ": inverse", single=True)
            require(inverse.encode("utf-8") == data, filename + ": runtime inverse differs")
            data = replacement.encode("utf-8")
            changed[filename] = pin(data)
        else:
            unchanged.append(filename)
        put(filename, data)

    for filename in config["builder"]["normal_files"]:
        put("builder/" + filename, builder[filename])
    for filename in ("ci-build.py", "source-pins.json", "source-receipt.json"):
        put("builder-provenance/" + filename, builder[filename])
    write("builder-sources.json", {n: digest(builder[n]) for n in config["builder"]["normal_files"]})
    write("products.json", config["products"])
    for role, item in evidence.items():
        ci, top = item["values"]["ci-execution.json"], item["values"]["manifest.json"]
        require(ci["actual_source_pins"] == config["builder"]["normal_source_pins"],
                role + ": actual complete normal producer source pins differ")
        for filename in config["builder"]["normal_files"]:
            require(ci["actual_source_pins"][filename] == pin(builder[filename])
                    and top["source_hashes"][filename] == digest(builder[filename]),
                    role + ": actual normal helper source differs: " + filename)
        for filename, data in item["files"].items():
            put("evidence/" + role + "/" + filename, data)
    put("evidence/normal-audit-review.json", audit_data)
    put("evidence/audit-source-acquisition.json", acquisition_data)

    plan = decode(base["plan.json"])
    original_plan = copy.deepcopy(plan)
    candidate = config["candidate_role"]
    plan.update(schema=config["output"]["plan_schema"],
                roles={"p0": "parent", "c0": candidate, "p1": "parent"},
                source_scope=config["source_scope"])
    inverse_plan = copy.deepcopy(plan)
    for field in ("schema", "roles", "source_scope"):
        inverse_plan[field] = original_plan[field]
    require(inverse_plan == original_plan, "only plan identity fields may change")
    write("plan.json", plan)
    metadata = decode(base["measurement-sources.json"])
    metadata["lua"]["run.py"] = digest((out / "lua/run.py").read_bytes())
    require(set(metadata) == {"ordinary", "lua"}
            and set(metadata["lua"]) == {"run.py", "service_launch.py"}, "measurement source roster differs")
    for family, entries in metadata.items():
        for filename, expected in entries.items():
            require(digest((out / family / filename).read_bytes()) == expected,
                    "measurement identity differs: " + family + "/" + filename)
    write("measurement-sources.json", metadata)

    workflow = decode(base[old_workflow])
    original_workflow = copy.deepcopy(workflow)
    def relocate(value):
        if isinstance(value, str):
            return value.replace(lock["base"]["directory"], config["output"]["package"])
        if isinstance(value, list):
            return [relocate(v) for v in value]
        if isinstance(value, dict):
            return {k: relocate(v) for k, v in value.items()}
        return value
    workflow = relocate(workflow)
    workflow["name"] = config["output"]["workflow_name"]
    workflow["concurrency"]["group"] = config["output"]["branch"].split("/")[-1]
    workflow["on"]["push"]["branches"] = [config["output"]["branch"]]
    downloads = [step for step in workflow["jobs"]["measure"]["steps"]
                 if step.get("uses") == "actions/download-artifact@v4"]
    require(len(downloads) == 2, "two normal artifacts are required")
    for step, role in zip(downloads, ("parent", candidate), strict=True):
        step["name"] = "Download exact default-CGU1 " + role + " artifact"
        step["with"].update(name=config["products"][role]["artifact"],
                            path="artifacts/" + role,
                            **{"run-id": config["products"][role]["run_id"]})
    uploads = [step for step in workflow["jobs"]["measure"]["steps"]
               if step.get("uses") == "actions/upload-artifact@v4"]
    require(len(uploads) == 1, "raw upload step roster differs")
    uploads[0]["with"]["name"] = config["output"]["artifact_output_name"]
    # Restore precisely the prospective identity fields, then compare the whole
    # structure. Timing, matrix/order, permissions, ownership and retention stay.
    restored = copy.deepcopy(workflow)
    for field in ("name", "concurrency", "on"):
        restored[field] = original_workflow[field]
    for current, prior in zip(restored["jobs"]["measure"]["steps"],
                              original_workflow["jobs"]["measure"]["steps"], strict=True):
        if current.get("uses") in ("actions/download-artifact@v4", "actions/upload-artifact@v4"):
            current["name"], current["with"] = prior["name"], prior["with"]
        elif "run" in current:
            current["run"] = current["run"].replace(config["output"]["package"], lock["base"]["directory"])
        elif current.get("uses") == "actions/checkout@v4":
            current["with"]["sparse-checkout"] = current["with"]["sparse-checkout"].replace(
                config["output"]["package"], lock["base"]["directory"])
    require(restored == original_workflow, "workflow changed beyond declared identity bindings")
    write(config["output"]["workflow"], workflow)

    for filename, expected in config["derived_runtime_pins"].items():
        check_pin((out / relative(filename)).read_bytes(), expected, "prospective source " + filename)
    counts = exact_orders(plan, decode(base["expected-orders.json"]), lock["cells"])
    identities = ordinary_identity_proof(out, metadata)
    original_builder = decode(base["builder-sources.json"])
    same = [n for n in config["builder"]["normal_files"] if digest(builder[n]) == original_builder[n]]
    require(len(same) == 11, "the eleven unchanged normal workload/driver sources differ")
    put("preparation/source-lock.json", lock_data)
    put("preparation/prepare.py", Path(__file__).read_bytes())
    put("PLAN.md", (here / "PLAN.md").read_bytes())
    write("source-boundary.json", dict(
        schema="pr158-independent-pair-source-boundary-r1", group=name,
        exact_source_scope=config["source_scope"], base_measurement=lock["base"]["commit"],
        base_package=lock["base"]["directory"], normal_audit=lock["audit"]["review"],
        full_three_group_review_retained=True, selected_group=name,
        actual_normal_body_controls=body_controls, product_runs=0, compiler_runs=0,
        prospective_1377=True, performance_accepted=False,
        prior_zero_receipts_relabelled=False, raw_normal_records_preserved_exactly=True))
    parsed = []
    for path in sorted(out.rglob("*.py")):
        ast.parse(path.read_text(), filename=str(path))
        parsed.append(path.relative_to(out).as_posix())
    write("source-static-checks.json", dict(
        schema="pr158-independent-pair-static-checks-r1", group=name,
        parsed_without_import=parsed, original_1377_orders_recomputed=counts,
        identity_only_runtime_changes=changed, unchanged_base_sources=unchanged,
        original_normal_builder_unchanged_11=same, ordinary_identity=identities,
        plan_identity_only_inverse=True, workflow_identity_only_inverse=True,
        runtime_identity_only_inverse=True, product_runs=0, compiler_runs=0, source_module_imports=0))
    for item in evidence.values():
        for filename, data in item["files"].items():
            require((item["folder"] / filename).read_bytes() == data,
                    "normal evidence changed during source preparation")
    pins = {p.relative_to(out).as_posix(): pin(p.read_bytes())
            for p in sorted(out.rglob("*")) if p.is_file()}
    write("source-pins.json", pins)
    write("artifact-pins.json", dict(schema=config["output"]["artifact_schema"],
        complete=True, source_pins_sha256=digest((out / "source-pins.json").read_bytes()),
        products=config["artifact_bindings"]))
    receipt = dict(schema=config["output"]["schema"], complete=True, source_only=True,
        actual_normal_audit_bound=lock["audit"]["review"], actual_audit_artifact=lock["audit"]["artifact"],
        group=name, source_pins=pin((out / "source-pins.json").read_bytes()),
        files={p.relative_to(out).as_posix(): pin(p.read_bytes()) for p in sorted(out.rglob("*")) if p.is_file()},
        all_1377_original_order=True, verifier_predicates_unchanged=True,
        performance_accepted=False, product_runs=0, compiler_runs=0, benchmark_runs=0)
    write("source-receipt.json", receipt)
    publication = dict(schema="pr158-independent-pair-publication-r1",
        publication_manifest_self_destination=config["output"]["package"] + "/publication-files.json",
        source_files=[], actual_normal_audit_sha256=lock["audit"]["review"]["sha256"])
    for path in sorted(out.rglob("*")):
        if path.is_file():
            filename = path.relative_to(out).as_posix()
            publication["source_files"].append(dict(local_path=filename,
                destination=config["output"]["package"] + "/" + filename, **pin(path.read_bytes())))
    publication["source_files"].append(dict(local_path=config["output"]["workflow"],
        destination=".github/workflows/" + config["output"]["workflow"],
        **pin((out / config["output"]["workflow"]).read_bytes())))
    write("publication-files.json", publication)
    return dict(complete=True, group=name, source_receipt=pin((out / "source-receipt.json").read_bytes()),
                source_pins=pin((out / "source-pins.json").read_bytes()),
                publication=pin((out / "publication-files.json").read_bytes()),
                publication_entries=len(publication["source_files"]), cell_counts=counts,
                actual_normal_body_controls=body_controls)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit-root", type=Path, required=True)
    parser.add_argument("--acquisition", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--group", choices=("memory_route", "lua_body"), required=True)
    parser.add_argument("--source-cache", type=Path)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    lock_data = (here / "source-lock.json").read_bytes()
    require(digest(lock_data) == LOCK_SHA, "source lock changed")
    lock = decode(lock_data)
    require(lock["schema"] == "pr158-memory-route-lua-body-paired-measure-preparation-lock-r1"
            and lock["repository"] == REPO, "preparation lock differs")
    out = args.output.absolute()
    require(not out.exists() and not out.is_symlink(), "output must be new")
    out.mkdir(parents=True)
    out = out.resolve()
    report_path = out / "preparation.json"
    report = dict(schema=NEW_SCHEMA, complete=False, stage="actual audit acquisition", error=None,
                  groups={}, fetched_sources={}, product_runs=0, compiler_runs=0,
                  benchmark_runs=0, source_module_imports=0)
    cache = args.source_cache.resolve() if args.source_cache else None
    def source(label, name, group, expected):
        cached = cache / relative(label + "/" + name) if cache else None
        if cached is not None and cached.is_file():
            data = read_regular(cached, expected, label + "/" + name)
            origin = "provided cache, exact body hash checked"
        else:
            data = fetch_public(group["commit"], group["directory"], name, expected)
            origin = "fixed public commit/path"
        data.decode("utf-8")
        report["fetched_sources"][label + "/" + name] = dict(**pin(data), origin=origin)
        save(report_path, report)
        return data
    save(report_path, report)
    try:
        audit_root = args.audit_root.resolve(strict=True)
        require(audit_root.is_dir() and not args.audit_root.is_symlink(), "audit root is not a regular directory")
        acquisition_data = args.acquisition.read_bytes()
        acquisition = decode(acquisition_data)
        fixed = lock["audit"]["artifact"]
        require(acquisition["complete"] is True and acquisition["every_zip_member_body_read"] is True
                and acquisition["artifact_id"] == fixed["id"] and acquisition["run_id"] == fixed["run_id"]
                and acquisition["head"] == fixed["head"]
                and acquisition["actual_zip"] == dict(bytes=fixed["bytes"], sha256=fixed["sha256"]),
                "fixed audit acquisition is incomplete or different")
        require(acquisition["metadata"]["name"] == fixed["name"]
                and acquisition["product_executions"] == 0 and acquisition["compiler_executions"] == 0,
                "audit acquisition identity/execution scope differs")
        read_regular(args.acquisition.parent / "original.zip",
                     dict(bytes=fixed["bytes"], sha256=fixed["sha256"]), "original audit ZIP")
        audit_data = read_regular(audit_root / "review.json", lock["audit"]["review"], "actual audit review")
        audit = decode(audit_data)
        require(audit["schema"] == lock["audit"]["schema"] and audit["complete"] is True
                and audit["product_executions"] == 0 and audit["compiler_executions"] == 0,
                "fixed normal artifact audit is not complete")
        require(acquisition["members"]["review.json"]["sha256"] == digest(audit_data),
                "actual audit review is not in the verified ZIP")
        report["stage"] = "fixed executed template sources"
        published = source("template", "publication-files.json", lock["base"], lock["base"]["publication_manifest"])
        source_pins = decode(source("template", "source-pins.json", lock["base"], lock["base"]["source_pins"]))
        publication = decode(published)
        all_files = {}
        for row in publication["source_files"]:
            name = relative(row["local_path"]).as_posix()
            expected = {"bytes": row["bytes"], "sha256": row["sha256"]}
            require(all_files.setdefault(name, expected) == expected, "template duplicate identity differs")
        require(len(all_files) + 1 == lock["base"]["template_unique_file_count"]
                and sum(v["bytes"] for v in all_files.values()) + len(published) == lock["base"]["template_unique_bytes"],
                "executed template publication inventory differs")
        for name, expected in lock["base"]["runtime_files"].items():
            require(source_pins[name] == expected == all_files[name], "template runtime pin differs: " + name)
        base = {name: source("template", name, lock["base"], expected)
                for name, expected in lock["base"]["runtime_files"].items()}
        for group_name, config in ((args.group, lock["groups"][args.group]),):
            report["stage"] = group_name + ": actual eight-record evidence"
            save(report_path, report)
            evidence, controls = check_audit(audit, audit_root, group_name, config, lock["audit"]["small_records"])
            for role, item in evidence.items():
                for filename, data in item["files"].items():
                    member = config["audit_evidence"][role]["directory"] + "/" + filename
                    require(acquisition["members"][member]["bytes"] == len(data)
                            and acquisition["members"][member]["sha256"] == digest(data)
                            and acquisition["members"][member]["crc_checked_to_eof"] is True,
                            "small normal record is not the verified actual ZIP member: " + member)
            report["stage"] = group_name + ": exact actual normal builder sources"
            builder = {name: source(group_name + "-builder", name, config["builder"], expected)
                       for name, expected in config["builder"]["files"].items()}
            report["stage"] = group_name + ": prospective source derivation"
            save(report_path, report)
            report["groups"][group_name] = prepare_group(
                out / group_name, group_name, config, lock, lock_data, base, builder,
                audit_data, acquisition_data, evidence, controls, here)
            save(report_path, report)
        require((audit_root / "review.json").read_bytes() == audit_data
                and args.acquisition.read_bytes() == acquisition_data,
                "actual audit input changed during preparation")
        report.update(complete=True, stage="complete")
    except BaseException as error:
        report["error"] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        save(report_path, report)
        # Keep the already exercised source exporter unchanged: each selected
        # package has its own companion status and its own job/log stream.
        selected = dict(report["groups"].get(args.group, {}))
        selected.update(complete=report["complete"] and selected.get("complete") is True,
                        stage=report["stage"], error=report["error"],
                        product_runs=0, cargo_runs=0, compiler_runs=0, benchmark_runs=0)
        save(out / (args.group + ".preparation.json"), selected)
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
