#!/usr/bin/env python3
"""Prepare exact main/e08 ordinary sources from completed normal audit evidence.
No product, compiler, timing driver, measured module import or Git mutation.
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

LOCK_SHA = "180d18ebe2d7b11248912c525dec811ab9ba5504ed618b0b087a441591fc327b"
REPO = "nazozero/nazo-state"
NEW_SCHEMA = "pr158-global-main-e08-measure-source-preparation-r1"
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



def planned_order(family, cases, roles, blocks, seed):
    rng = random.Random(seed)
    mutable = copy.deepcopy(cases)
    order = []
    for block in range(blocks):
        if family == 'ordinary':
            rng.shuffle(mutable)
            ordered = mutable
        else:
            ordered = rng.sample(cases, len(cases))
        for case in ordered:
            for role in rng.sample(roles, len(roles)):
                order.append([block, role, *case] if family == 'ordinary' else [block, role, case['id']])
    return order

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


def function(code, name):
    tree = ast.parse(code)
    values = [node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == name]
    require(len(values) == 1, "function roster differs: " + name)
    return ast.get_source_segment(code, values[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit-root", type=Path, required=True)
    parser.add_argument("--acquisition", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    lock_data = (here / "source-lock.json").read_bytes()
    require(digest(lock_data) == LOCK_SHA, "fixed source lock changed")
    lock = decode(lock_data)
    require(lock["schema"] == "pr158-global-main-e08-measure-source-lock-r1"
            and lock["repository"] == REPO, "source lock identity differs")
    root = args.output.absolute()
    require(not root.exists() and not root.is_symlink(), "output must be new")
    root.mkdir(parents=True)
    root = root.resolve()
    out = root / "main_e08"
    out.mkdir()
    status = dict(schema=NEW_SCHEMA, complete=False, stage="normal audit input",
                  error=None, product_runs=0, cargo_runs=0, compiler_runs=0,
                  benchmark_runs=0, source_module_imports=0)
    def checkpoint():
        save(root / "preparation.json", status)
        save(root / "main_e08.preparation.json", status)
    def put(name, data):
        path = out / relative(name)
        path.parent.mkdir(parents=True, exist_ok=True)
        require(not path.exists(), "duplicate source destination: " + name)
        data.decode("utf-8")
        path.write_bytes(data)
    def write(name, value):
        put(name, encode(value))
    checkpoint()
    try:
        audit_root = args.audit_root.resolve(strict=True)
        require(audit_root.is_dir() and not args.audit_root.is_symlink(), "audit root is not regular")
        acquisition_data = args.acquisition.read_bytes()
        acquisition = decode(acquisition_data)
        expected = lock["audit"]["artifact"]
        require(acquisition["complete"] is True and acquisition["every_zip_member_body_read"] is True
                and acquisition["artifact_id"] == expected["id"]
                and acquisition["run_id"] == expected["run_id"] and acquisition["head"] == expected["head"]
                and acquisition["metadata"]["name"] == expected["name"]
                and acquisition["actual_zip"] == dict(bytes=expected["bytes"], sha256=expected["sha256"])
                and acquisition["product_executions"] == acquisition["compiler_executions"] == 0,
                "actual normal audit acquisition differs")
        read_regular(args.acquisition.parent / "original.zip",
                     dict(bytes=expected["bytes"], sha256=expected["sha256"]), "actual audit ZIP")
        review_data = read_regular(audit_root / "review.json", lock["audit"]["review"], "actual review")
        review = decode(review_data)
        require(review["schema"] == lock["audit"]["schema"] and review["complete"] is True
                and review["product_executions"] == review["compiler_executions"] == 0,
                "normal audit is not complete")
        require(acquisition["members"]["review.json"]["sha256"] == digest(review_data),
                "review is not an acquired ZIP member")
        group = review["groups"]["main_e08"]
        require(group["complete"] is True and group["each_exact_role_contract_passed"] is True
                and group["same_normal_source_directory"] is True
                and group["feature_closure_equality_required"] is False
                and group["equal_normal_feature_closure"] is False
                and set(group["roles"]) == {"main", "e08"},
                "exact main/e08 normal audit contract differs")
        snapshots = {}
        for role in ("main", "e08"):
            row, spec = group["roles"][role], lock["audit"]["roles"][role]
            product, binding = lock["products"][role], lock["artifact_bindings"][role]
            require(row["complete"] is True and row["directory"] == spec["directory"]
                    and row["records"] == spec["records"]
                    and set(row["records"]) == set(lock["audit"]["small_records"])
                    and row["elf_bodies"] == spec["elf_bodies"],
                    role + ": normal evidence roster differs")
            for field in ("source", "tree", "harness", "run_id"):
                require(row[field] == product[field], role + ": actual source identity differs")
            require(row["artifact_id"] == binding["artifact_id"] and row["name"] == product["artifact"]
                    and row["manifest"]["sha256"] == binding["manifest_sha256"]
                    and row["ordinary_manifest"]["sha256"] == binding["ordinary_manifest_sha256"],
                    role + ": actual manifest/artifact binding differs")
            for field in ("zip", "archive"):
                require(row[field] == dict(bytes=binding[field + "_bytes"],
                                           sha256=binding[field + "_sha256"]),
                        role + ": fixed normal " + field + " differs")
            folder = audit_root / relative(row["directory"])
            require(folder.resolve().is_relative_to(audit_root), "normal evidence escapes its root")
            values = {}
            for name in lock["audit"]["small_records"]:
                data = read_regular(folder / relative(name), row["records"][name], role + "/" + name)
                member = row["directory"] + "/" + name
                require(acquisition["members"][member]["bytes"] == len(data)
                        and acquisition["members"][member]["sha256"] == digest(data)
                        and acquisition["members"][member]["crc_checked_to_eof"] is True,
                        "normal record is not an acquired ZIP member")
                snapshots[member] = data
                values[name] = decode(data)
                put("evidence/" + role + "/" + name, data)
            top, normal, controls, ci = (values[n] for n in (
                "manifest.json", "normal-build.json", "controls-manifest.json", "ci-execution.json"))
            require(top["complete"] is True and normal["complete"] is True
                    and controls["complete"] is True and ci["complete"] is True
                    and top["base"] == normal and ci["actual_head"] == product["source"]
                    and ci["actual_tree"] == product["tree"] and ci["harness_head"] == product["harness"]
                    and ci["ci_wrapper_sha256"] == product["ci_wrapper_sha256"]
                    and ci["actual_source_pins"] == lock["builder"]["actual_source_pins"],
                    role + ": actual normal producer differs")
            require(top["normal_comparison_contract"] == row["feature_contract"]
                    and row["feature_contract"]["source_role"] == role
                    and row["feature_contract"]["expected_core_features"] == product["native_features"]
                    and row["feature_contract"]["expected_server_features"] == product["server_features"]
                    and normal["normal_rustc_contract"] == row["actual_rustc_commands"]
                        == values["normal-rustc-contract.json"]["commands"]
                    and len(row["actual_rustc_commands"]) == 3,
                    role + ": complete per-source closure/raw compiler evidence differs")
            names = {"server", "control-native-driver", "control-wire-driver"}
            if role == "e08":
                names |= {"control-commands-driver", "wire-driver", "commands-driver"}
            require(set(row["elf_bodies"]) == names
                    and all(v["magic_hex"] == "7f454c46" and v["bytes"] > 0
                            for v in row["elf_bodies"].values()),
                    role + ": actual ELF body scope differs")
        require(group["roles"]["main"]["elf_bodies"]["control-wire-driver"]
                == group["roles"]["e08"]["elf_bodies"]["control-wire-driver"],
                "shared original wire driver ELF differs")
        put("evidence/normal-audit-review.json", review_data)
        put("evidence/audit-source-acquisition.json", acquisition_data)
        status["stage"] = "fixed executed sources"
        checkpoint()
        base = lock["base"]
        old_pins = decode(fetch_public(base["commit"], base["directory"],
                                      "source-pins.json", base["source_pins"]))
        originals = {}
        for name, expected_pin in base["unchanged"].items():
            require(old_pins[name] == expected_pin, "executed source pin differs")
            data = fetch_public(base["commit"], base["directory"], name, expected_pin)
            put(name, data)
            originals[name] = data
        for name, expected_pin in base["provenance"].items():
            require(old_pins[name] == expected_pin, "source provenance pin differs")
            data = fetch_public(base["commit"], base["directory"], name, expected_pin)
            put("provenance/zero-r2-" + name, data)
            originals[name] = data
        for name, expected_pin in lock["overlays"].items():
            put(name, fetch_blob(expected_pin["git_blob"], expected_pin))
        builder = {}
        for name, expected_pin in lock["builder"]["files"].items():
            data = fetch_public(lock["builder"]["commit"], lock["builder"]["directory"], name, expected_pin)
            builder[name] = data
            prefix = "builder/" if name in lock["builder"]["normal_files"] else "builder-provenance/"
            put(prefix + name, data)
        builder_hashes = {name: digest(builder[name]) for name in lock["builder"]["normal_files"]}
        require(builder_hashes == decode((out / "builder-sources.json").read_bytes()),
                "actual normal builder source map differs")
        for role in ("main", "e08"):
            top = decode((out / "evidence" / role / "manifest.json").read_bytes())
            require(top["source_hashes"] == builder_hashes, "retained actual normal producer changed")
        require(decode((out / "products.json").read_bytes()) == lock["products"],
                "exact normal products differ")
        status["stage"] = "prospective ordinary schedule and source checks"
        checkpoint()
        plan = decode((out / "plan.json").read_bytes())
        previous = decode(originals["plan.json"])
        require(plan["roles"] == {"p0": "main", "c0": "e08", "p1": "main"}
                and plan["role_order"] == ["p0", "c0", "p1"]
                and plan["total_cells"] == 612 and set(plan["jobs"]) == set(lock["cells"])
                and plan["storage_preflight"] == previous["storage_preflight"],
                "prospective shared ordinary plan differs")
        orders, count = {}, 0
        old_budgets = decode(originals["case-budgets.json"])
        budgets = decode((out / "case-budgets.json").read_bytes())
        require(set(budgets) == set(lock["cells"]), "budget job roster differs")
        for job, item in plan["jobs"].items():
            prior = previous["jobs"][job]
            require(item["family"] == "ordinary" and item["surfaces"] == ["native", "tcp", "tcp4"]
                    and item["modes"] == prior["modes"] and item["mode"] == prior["mode"]
                    and item["parameters"] == prior["parameters"]
                    and item["workloads"] == prior["workloads"],
                    "original ordinary parameters or full common workload set changed")
            cases = [[surface, mode, workload] for surface in item["surfaces"] for mode in item["modes"]
                     for workload in item["workloads"]
                     if (workload != "queue8192" or mode == "memory")
                     and (surface != "tcp4" or workload not in ("push", "queue8", "queue8192"))]
            require(item["cases"] == cases and item["expected_cells"] == lock["cells"][job],
                    "common API case exclusions or count differs")
            require(set(budgets[job]) == {"/".join(c) for c in cases}, "budget case roster differs")
            for surface, mode, workload in cases:
                source_surface = "tcp" if surface == "native" else surface
                require(budgets[job]["/".join((surface, mode, workload))]
                        == old_budgets[job]["/".join((source_surface, mode, workload))],
                        "original equal-one-client or TCP4 WAL formula budget changed")
            params = item["parameters"]
            orders[job] = planned_order("ordinary", cases, plan["role_order"],
                                        params["blocks"], params["seed"])
            require(len(orders[job]) == item["expected_cells"], "prospective RNG roster differs")
            count += len(orders[job])
        require(count == 612, "complete ordinary roster differs")
        write("expected-orders.json", orders)
        new_ci = (out / "ci-measure.py").read_text()
        old_ci = originals["ci-measure.py"].decode("utf-8")
        for name in ("capture_host", "preserve_original_records", "planned_order"):
            require(function(new_ci, name) == function(old_ci, name), "original coordinator changed: " + name)
        require(function(new_ci, "planned_order") == function(Path(__file__).read_text(), "planned_order"),
                "prospective and actual schedule algorithms differ")
        marker = "    finally:\n        stage = execution.get('runner')"
        require(new_ci[new_ci.index(marker):] == old_ci[old_ci.index(marker):],
                "original owned-runner finalization changed")
        new_import = (out / "artifact_import.py").read_text()
        old_import = originals["artifact_import.py"].decode("utf-8")
        for name in ("require", "sha", "identity", "read", "save", "cargo_rows", "selected", "link_profiles"):
            require(function(new_import, name) == function(old_import, name),
                    "original raw import predicate changed: " + name)
        begin, end = "    with tarfile.open(packed,", "    base_dir = destination / role"
        require(new_import[new_import.index(begin):new_import.index(end)]
                == old_import[old_import.index(begin):old_import.index(end)],
                "original whole-archive inventory verification changed")
        metadata = decode((out / "measurement-sources.json").read_bytes())
        require(set(metadata) == {"ordinary"}, "only ordinary measurement sources are allowed")
        for name, expected_hash in metadata["ordinary"].items():
            require(digest((out / "ordinary" / name).read_bytes()) == expected_hash,
                    "original ordinary source identity differs")
        ordinary_identity = ordinary_identity_proof(out, metadata)
        parsed = []
        for path in sorted(out.rglob("*.py")):
            ast.parse(path.read_text(), filename=str(path))
            parsed.append(path.relative_to(out).as_posix())
        put("preparation/source-lock.json", lock_data)
        put("preparation/prepare.py", Path(__file__).read_bytes())
        put("README.md", (here / "README.md").read_bytes())
        write("source-static-checks.json", dict(
            complete=True, parsed_without_import=parsed, cells=lock["cells"],
            prospective_orders_generated_before_measurement=True,
            original_schedule_algorithm=True, original_owned_finalization=True,
            original_archive_inventory_verification=True, ordinary_identity=ordinary_identity,
            original_timing_and_sample_parameters=True, original_WAL_budgets=True,
            normal_closures_checked_independently=True, synthetic_main_APIs=False,
            product_runs=0, compiler_runs=0, benchmark_runs=0))
        require((audit_root / "review.json").read_bytes() == review_data
                and args.acquisition.read_bytes() == acquisition_data
                and all((audit_root / name).read_bytes() == data for name, data in snapshots.items()),
                "actual evidence changed during source generation")
        pins = {p.relative_to(out).as_posix(): pin(p.read_bytes())
                for p in sorted(out.rglob("*")) if p.is_file()}
        write("source-pins.json", pins)
        write("artifact-pins.json", dict(schema=lock["output"]["artifact_schema"], complete=True,
            source_pins_sha256=digest((out / "source-pins.json").read_bytes()),
            products=lock["artifact_bindings"]))
        write("source-receipt.json", dict(schema=lock["output"]["source_schema"],
            complete=True, source_only=True, cells=lock["cells"], total_cells=612,
            actual_normal_audit=lock["audit"]["review"],
            source_pins=pin((out / "source-pins.json").read_bytes()),
            files={p.relative_to(out).as_posix(): pin(p.read_bytes())
                   for p in sorted(out.rglob("*")) if p.is_file()},
            product_runs=0, compiler_runs=0, benchmark_runs=0, performance_accepted=False))
        publication = dict(schema="pr158-global-main-e08-measure-publication-r1",
            publication_manifest_self_destination=lock["output"]["package"] + "/publication-files.json",
            source_files=[])
        for path in sorted(out.rglob("*")):
            if path.is_file():
                name = path.relative_to(out).as_posix()
                publication["source_files"].append(dict(local_path=name,
                    destination=lock["output"]["package"] + "/" + name, **pin(path.read_bytes())))
        name = lock["output"]["workflow"]
        publication["source_files"].append(dict(local_path=name,
            destination=".github/workflows/" + name, **pin((out / name).read_bytes())))
        write("publication-files.json", publication)
        status.update(complete=True, stage="complete", cell_counts=lock["cells"],
            source_pins=pin((out / "source-pins.json").read_bytes()),
            source_receipt=pin((out / "source-receipt.json").read_bytes()),
            publication=pin((out / "publication-files.json").read_bytes()),
            publication_entries=len(publication["source_files"]))
    except BaseException as error:
        status["error"] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        checkpoint()
    print(json.dumps(status, sort_keys=True))


if __name__ == "__main__":
    main()
