#!/usr/bin/env python3
"""Reuse one frozen D1 controller for the fixed D1+D2 versus original-parent study."""
import argparse
import ast
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from types import SimpleNamespace

BASE = "3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a"
INTERMEDIATE = "593384296395e922392b1c5e895fc769dee1e842"
INTERMEDIATE_TREE = "dbfc0b8d4d255983c5ce4052f62194ef68f5db9b"
PRODUCT = "9954b5e87efd7d4c49c9ae9db3739bdd2839c909"
PRODUCT_TREE = "5a3da5775aaeada65f4269d592df13e668067276"
SOURCE = "5dd982370e2db6e355174a01cb333d81c6d55aa6"
OLD_PREFIX = "research/pr158-session-c-dispatch-id-study-20261212/"
PREFIX = "research/pr158-session-c-deferred-name-study-20261212/"
WORKFLOW = ".github/workflows/pr158-c-deferred-name-default.yml"
TRACKED = (PREFIX + "run.py", PREFIX + "pins.json", WORKFLOW)
MANIFEST = "docs/convergence/source-manifest.json"
PRODUCT_DELTA = ("crates/nazo-state-server/src/commands/dispatch_id.rs",
                 "crates/nazo-state-server/src/engine.rs", MANIFEST)
INPUTS = ("study.py", "plan.json", "effects_oracle.py", "build_resources.py",
          "boundary_wire.rs", "driver_build.py")
SCHEMA = "pr158-session-c-deferred-name-v1"
IDENTITY = dict(base=BASE, intermediate=INTERMEDIATE, intermediate_tree=INTERMEDIATE_TREE,
                product=PRODUCT, product_tree=PRODUCT_TREE, controller_source=SOURCE)
OBSERVATION = {
    "change": "sample() retains every numeric kB field from the already-read smaps_rollup lines",
    "extra_proc_reads": 0,
    "cpu_and_wall_sampling_order_changed": False,
    "original_rss_pss_logic_changed": False,
    "qualification_changed": False,
    "classification_fields": ["Pss_Anon", "Pss_File", "Pss_Shmem"],
    "missing_fields": "unavailable_missing_fields; descriptive only, never a gate or causal attribution",
    "cost": "Additional Python parsing inside the existing snapshot loop; symmetric in both arms",
}


def require(value, message):
    if not value:
        raise RuntimeError(message)


def sha(body):
    return hashlib.sha256(body).hexdigest()


def encoded(value):
    return (json.dumps(value, indent=2, sort_keys=True) + "\n").encode()


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180).stdout


def ensure_commit(repo, commit, fetch):
    try:
        git(repo, "cat-file", "-e", commit + "^{commit}")
    except subprocess.CalledProcessError:
        require(fetch, "pure check requires the existing Git object: " + commit)
        git(repo, "fetch", "--no-tags", "--depth=1", "--filter=blob:none", "origin", commit)


def parents(body):
    return re.findall(r"(?m)^parent ([0-9a-f]{40})$", body.decode())


def check_chain(parent_of_product, parent_of_intermediate, intermediate_tree, product_tree, delta):
    require(parent_of_product == [INTERMEDIATE], "D2 must have exactly the fixed D1 parent")
    require(parent_of_intermediate == [BASE], "D1 must have exactly the fixed original parent")
    require(intermediate_tree == INTERMEDIATE_TREE, "D1 tree changed")
    require(product_tree == PRODUCT_TREE, "D2 tree changed")
    require(set(delta) == set(PRODUCT_DELTA), "D2 changed paths differ from the frozen three paths")


def chain_controls():
    good = ([INTERMEDIATE], [BASE], INTERMEDIATE_TREE, PRODUCT_TREE, list(PRODUCT_DELTA))
    check_chain(*good)
    bad = ([BASE], [INTERMEDIATE, BASE], "0" * 40, "1" * 40, [*PRODUCT_DELTA, "Cargo.toml"])
    for index, changed in enumerate(bad):
        case = list(good)
        case[index] = changed
        try:
            check_chain(*case)
        except RuntimeError:
            continue
        raise RuntimeError("wrong product-chain control accepted: " + str(index))
    return dict(positive=1, rejected=5)


def load_inputs(repo, pins, fetch):
    require(pins["schema"] == SCHEMA and pins["identity"] == IDENTITY, "reuse identity changed")
    require(pins["observation_delta"] == OBSERVATION, "observation change was not frozen")
    require(tuple(pins["tracked_files"]) == TRACKED, "new tracked file set changed")
    require(set(pins["inputs"]) == set(INPUTS), "inherited file set changed")
    for commit in (SOURCE, BASE, INTERMEDIATE, PRODUCT):
        ensure_commit(repo, commit, fetch)
    require(git(repo, "rev-parse", SOURCE + "^{tree}").decode().strip() == pins["controller_tree"],
            "inherited controller tree changed")
    check_chain(parents(git(repo, "cat-file", "-p", PRODUCT)),
                parents(git(repo, "cat-file", "-p", INTERMEDIATE)),
                git(repo, "rev-parse", INTERMEDIATE + "^{tree}").decode().strip(),
                git(repo, "rev-parse", PRODUCT + "^{tree}").decode().strip(),
                git(repo, "diff", "--name-only", INTERMEDIATE, PRODUCT).decode().splitlines())
    bodies = {}
    for name in INPUTS:
        pin = pins["inputs"][name]
        require(pin["path"] == OLD_PREFIX + name, "inherited path changed: " + name)
        spec = SOURCE + ":" + pin["path"]
        body = git(repo, "show", spec)
        require(git(repo, "rev-parse", spec).decode().strip() == pin["blob"]
                and sha(body) == pin["sha256"], "inherited Git input changed: " + name)
        bodies[name] = body
    original_plan = json.loads(bodies["plan.json"])
    require(set(pins["product_blobs"]) == set(original_plan["production_paths"]), "product paths changed")
    for path, expected in pins["product_blobs"].items():
        require(git(repo, "rev-parse", PRODUCT + ":" + path).decode().strip() == expected,
                "D2 production blob changed: " + path)
    return bodies


def replace_once(text, old, new):
    require(text.count(old) == 1, "identity patch is missing or ambiguous: " + old[:100])
    return text.replace(old, new, 1)


def replace_assignment(text, name, value):
    matches = re.findall(r"(?m)^" + re.escape(name) + r" = .*?$", text)
    require(len(matches) == 1, "constant patch is missing or ambiguous: " + name)
    return replace_once(text, matches[0], name + " = " + repr(value))


def function_sources(text):
    result = {}
    def visit(node, prefix=""):
        for child in ast.iter_child_nodes(node):
            if isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                name = prefix + child.name
                if not isinstance(child, ast.ClassDef):
                    require(name not in result, "ambiguous function identity: " + name)
                    result[name] = ast.get_source_segment(text, child).encode()
                visit(child, name + ".")
            else:
                visit(child, prefix)
    visit(ast.parse(text))
    return result


def generate(bodies, pins):
    old = bodies["study.py"].decode()
    text = old
    product_blobs = dict(sorted(pins["product_blobs"].items()))
    for name, value in (("PRODUCT_COMMIT", PRODUCT), ("PRODUCT_TREE", PRODUCT_TREE),
                        ("PRODUCT_BLOBS", product_blobs)):
        text = replace_assignment(text, name, value)
    text = replace_once(text, 'ACTIVE = set()',
        f'REUSE_SOURCE = {SOURCE!r}\nREUSE_PREFIX = {PREFIX!r}\n'
        f'REUSE_FILES = {TRACKED!r}\nINTERMEDIATE_COMMIT = {INTERMEDIATE!r}\n'
        f'INTERMEDIATE_TREE = {INTERMEDIATE_TREE!r}\nD2_DELTA = {PRODUCT_DELTA!r}\nACTIVE = set()')
    require(text.count('"pr158-session-c-dispatch-id-v1"') == 2, "schema patch count changed")
    text = text.replace('"pr158-session-c-dispatch-id-v1"', repr(SCHEMA))
    text = replace_once(text,
        'Shared parent/parent AA; independent dispatch_id/parent AB. Exactly two product arms.',
        'Shared original-parent AA; fixed D1+D2/original-parent AB. Exactly two product arms.')
    text = replace_once(text,
        '    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():\n'
        '        if line.startswith("Pss:"):\n'
        '            result["pss_kib"] = int(line.split()[1])\n',
        '    result["smaps_rollup_kib"] = {}\n'
        '    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():\n'
        '        if line.startswith("Pss:"):\n'
        '            result["pss_kib"] = int(line.split()[1])\n'
        '        name, separator, rest = line.partition(":")\n'
        '        parts = rest.split()\n'
        '        if separator and len(parts) == 2 and parts[1] == "kB" and parts[0].isdigit():\n'
        '            result["smaps_rollup_kib"][name] = int(parts[0])\n'
        '    missing = [name for name in ("Pss_Anon", "Pss_File", "Pss_Shmem")\n'
        '               if name not in result["smaps_rollup_kib"]]\n'
        '    result["smaps_rollup_missing_fields"] = missing\n'
        '    result["smaps_rollup_classification_status"] = (\n'
        '        "unavailable_missing_fields" if missing else "available_descriptive_only")\n')
    text = replace_once(text,
        '                             ("embedded-driver", self.plan["embedded_driver_source"]["commit"])):',
        '                             ("intermediate-product", INTERMEDIATE_COMMIT),\n'
        '                             ("embedded-driver", self.plan["embedded_driver_source"]["commit"])):')
    text = replace_once(text,
        '        allowed = set(PRODUCT_PATHS) | {"docs/convergence/source-manifest.json",\n'
        '                                       ".github/workflows/pr158-c-dispatch-id-default.yml"}\n'
        '        require(set(PRODUCT_PATHS) <= set(changed), "missing intended dispatch_id production delta")\n'
        '        require(all(path in allowed or path.startswith(PREFIX) for path in changed),\n'
        '                "unrelated candidate source delta")\n',
        '        allowed = set(PRODUCT_PATHS) | set(REUSE_FILES) | {"docs/convergence/source-manifest.json"}\n'
        '        require(set(PRODUCT_PATHS) <= set(changed), "missing intended dispatch_id production delta")\n'
        '        require(set(changed) <= allowed, "unrelated candidate source delta")\n'
        '        study_delta = self.git("study-only-paths", "diff", "--name-status",\n'
        '                               PRODUCT_COMMIT, candidate).splitlines()\n'
        '        changes = [line.split("\\t") for line in study_delta]\n'
        '        require(all(len(row) == 2 for row in changes), "study file rename is not allowed")\n'
        '        changes = {path: status for status, path in changes}\n'
        '        require(set(REUSE_FILES) <= set(changes)\n'
        '                <= set(REUSE_FILES) | {"docs/convergence/source-manifest.json"}\n'
        '                and all(changes[path] == "A" for path in REUSE_FILES)\n'
        '                and changes.get("docs/convergence/source-manifest.json", "M") == "M",\n'
        '                "candidate must only add the three frozen study files and update the manifest")\n')
    text = replace_once(text,
        '        require(re.findall(r"(?m)^parent ([0-9a-f]{40})$", product_commit) == [self.plan["base"]],\n'
        '                "dispatch_id product must be an independent direct child of baseline")\n',
        '        require(re.findall(r"(?m)^parent ([0-9a-f]{40})$", product_commit) == [INTERMEDIATE_COMMIT],\n'
        '                "D2 must have exactly the fixed D1 parent")\n'
        '        intermediate = self.git("intermediate-parent", "cat-file", "-p", INTERMEDIATE_COMMIT)\n'
        '        require(re.findall(r"(?m)^parent ([0-9a-f]{40})$", intermediate) == [self.plan["base"]],\n'
        '                "D1 must have exactly the fixed original parent")\n'
        '        require(self.git("intermediate-tree", "rev-parse", INTERMEDIATE_COMMIT + "^{tree}").strip()\n'
        '                == INTERMEDIATE_TREE, "D1 product tree changed")\n'
        '        d2_paths = self.git("d2-only-paths", "diff", "--name-only",\n'
        '                            INTERMEDIATE_COMMIT, PRODUCT_COMMIT).splitlines()\n'
        '        require(set(d2_paths) == set(D2_DELTA), "D2 changed paths differ from the frozen three paths")\n')
    text = replace_once(text,
        '        frozen = {}\n'
        '        for name in ("study.py", "plan.json", "effects_oracle.py", "build_resources.py",\n'
        '                     "boundary_wire.rs", "driver_build.py"):\n'
        '            path = HERE / name\n'
        '            body = self.command("freeze-" + name.replace(".", "-"),\n'
        '                                ["git", "show", candidate + ":" + PREFIX + name], capture=True)\n'
        '            require(path.read_bytes() == body, "uncommitted common input: " + name)\n'
        '            frozen[name] = dict(bytes=len(body), sha256=sha(path))\n',
        '        production_identity["exact_product_chain"] = [self.plan["base"], INTERMEDIATE_COMMIT, PRODUCT_COMMIT]\n'
        '        frozen = {}\n'
        '        for index, name in enumerate(REUSE_FILES):\n'
        '            path = self.repo / name\n'
        '            body = self.command("freeze-reuse-" + str(index),\n'
        '                                ["git", "show", candidate + ":" + name], capture=True)\n'
        '            require(path.read_bytes() == body, "uncommitted reuse input: " + name)\n'
        '            frozen[name] = dict(bytes=len(body), sha256=sha(path))\n'
        '        reuse_pins = json.loads((self.repo / REUSE_PREFIX / "pins.json").read_text())\n'
        '        for name in ("study.py", "plan.json", "effects_oracle.py", "build_resources.py",\n'
        '                     "boundary_wire.rs", "driver_build.py"):\n'
        '            path = HERE / name\n'
        '            require(sha(path) == reuse_pins["generated_sha256"][name], "generated input changed: " + name)\n'
        '            if name not in ("study.py", "plan.json"):\n'
        '                body = self.command("freeze-" + name.replace(".", "-"),\n'
        '                                    ["git", "show", REUSE_SOURCE + ":" + PREFIX + name], capture=True)\n'
        '                require(path.read_bytes() == body, "inherited helper changed: " + name)\n'
        '            frozen[name] = dict(bytes=path.stat().st_size, sha256=sha(path))\n'
        '        self.report["controller_reuse"] = dict(source=REUSE_SOURCE,\n'
        '            generated_sha256=reuse_pins["generated_sha256"], proof=reuse_pins["proof"],\n'
        '            observation_delta=reuse_pins["observation_delta"])\n')
    text = replace_once(text,
        '        workflow_path = ".github/workflows/pr158-c-dispatch-id-default.yml"',
        '        workflow_path = ' + repr(WORKFLOW))
    plan = json.loads(bodies["plan.json"])
    plan.update(schema=SCHEMA, dispatch_id_product=PRODUCT, product_tree=PRODUCT_TREE,
                product_blobs=product_blobs)
    # The inherited runner_source still denotes the unchanged S3 helper lineage.
    generated = dict(bodies, **{"study.py": text.encode(),
                              "plan.json": (json.dumps(plan, indent=2) + "\n").encode()})
    before, after = function_sources(old), function_sources(text)
    require(before.keys() == after.keys(), "controller function set changed")
    changed = sorted(name for name in before if before[name] != after[name])
    require(changed == ["Study.__init__", "Study.prepare", "sample", "validate_plan"],
            "measurement or qualification function changed: " + repr(changed))
    unchanged = {name: sha(body) for name, body in before.items() if name not in changed}
    proof = dict(changed_functions=changed, unchanged_functions=len(unchanged),
                 unchanged_function_sha256=sha(encoded(unchanged)),
                 helpers_byte_identical=[name for name in INPUTS if name not in ("study.py", "plan.json")])
    diff = "".join(difflib.unified_diff(old.splitlines(True), text.splitlines(True),
                    fromfile=SOURCE + ":" + OLD_PREFIX + "study.py", tofile="generated/study.py"))
    diff += "".join(difflib.unified_diff(bodies["plan.json"].decode().splitlines(True),
                    generated["plan.json"].decode().splitlines(True),
                    fromfile=SOURCE + ":" + OLD_PREFIX + "plan.json", tofile="generated/plan.json"))
    return generated, proof, diff.encode()


def verify_tracked(repo, candidate):
    require(re.fullmatch(r"[0-9a-f]{40}", candidate), "full candidate SHA required")
    require(not os.environ.get("GITHUB_SHA") or os.environ["GITHUB_SHA"] == candidate, "not GITHUB_SHA")
    require(git(repo, "rev-parse", "HEAD").decode().strip() == candidate, "checkout moved")
    result = {}
    for path in TRACKED:
        body = (repo / path).read_bytes()
        require(body == git(repo, "show", candidate + ":" + path), "uncommitted study input: " + path)
        result[path] = dict(bytes=len(body), sha256=sha(body))
    return result


def verify_execution_path(repo, executing_path):
    actual = Path(executing_path).resolve()
    expected = (Path(repo).resolve() / PREFIX / "run.py").resolve()
    require(actual == expected, "executing wrapper is not the selected repository's frozen run.py")
    return actual


def execution_path_controls(repo):
    expected = (repo / PREFIX / "run.py").resolve()
    require(verify_execution_path(repo, expected) == expected, "valid wrapper path rejected")
    for wrong_repo, wrong_path in ((repo, expected.with_name("old_run.py")),
                                   (repo / "wrong-repository", expected)):
        try:
            verify_execution_path(wrong_repo, wrong_path)
        except RuntimeError:
            continue
        raise RuntimeError("wrong execution path/repository accepted")
    return dict(positive=1, rejected=2)


def verify_materialized_layout(repo, directory):
    root, actual = Path(repo).resolve(), Path(directory).resolve()
    research = (root / "research").resolve()
    require(research.parent == root and actual.parent == research
            and actual.name.startswith(".pr158-c-d2-")
            and (actual / "effects_oracle.py").resolve().parents[2] == root,
            "materialized oracle must retain the selected repository's research depth")
    return actual


def materialized_layout_controls(repo):
    expected = repo / "research" / ".pr158-c-d2-layout-control"
    require(verify_materialized_layout(repo, expected) == expected.resolve(), "valid oracle layout rejected")
    for wrong in (repo / ".pr158-c-d2-layout-control",
                  repo / "research" / "nested" / ".pr158-c-d2-layout-control"):
        try:
            verify_materialized_layout(repo, wrong)
        except RuntimeError:
            continue
        raise RuntimeError("wrong oracle ancestor accepted")
    return dict(positive=1, rejected=2)


def oracle_import_preflight(repo, directory, evidence):
    # Execute the actual, hash-checked oracle in a fresh isolated interpreter.
    # A non-main run name loads imports and the existing fixture, but cannot
    # enter the oracle's parser, compile a shim, or launch a service.
    code = '''import hashlib, json, runpy, sys
from pathlib import Path
oracle, repo = (Path(value).resolve() for value in sys.argv[1:])
assert oracle.parents[2] == repo, "oracle ROOT would differ from the selected checkout"
loaded = runpy.run_path(str(oracle), run_name="pr158_oracle_import_preflight")
assert loaded["ROOT"].resolve() == repo, "oracle imported from the wrong root"
sources = {}
for name in ("client_replies", "monitor", "replication_offsets", "wire", "matrix", "streams"):
    expected = (repo / "tools" / "redis_compat" / (name + ".py")).resolve()
    actual = Path(sys.modules[name].__file__).resolve()
    assert actual == expected and actual.is_relative_to(repo), "foreign module source: " + name
    sources[name] = {"path": str(actual), "sha256": hashlib.sha256(actual.read_bytes()).hexdigest()}
fixture = Path(loaded["_fixture"].__file__).resolve()
assert fixture == (repo / "crates/nazo-state-server/tests/linux/write_contract.py").resolve()
assert fixture.is_relative_to(repo), "foreign write_contract fixture"
sources["write_contract"] = {"path": str(fixture), "sha256": hashlib.sha256(fixture.read_bytes()).hexdigest()}
for name, relative in (("compatibility_scope", "tools/redis_compat/compatibility_scope.json"),
                       ("write_contract_probe", "tools/acceptance/write_contract_probe.c")):
    path = (repo / relative).resolve()
    assert path.is_relative_to(repo) and path.is_file(), "missing repository fixture: " + name
    sources[name] = {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
print(json.dumps({"status": "passed", "oracle": str(oracle), "root": str(repo), "sources": sources}, sort_keys=True))
'''
    command = [sys.executable, "-I", "-B", "-S", "-c", code,
               str(directory / "effects_oracle.py"), str(repo)]
    stdout, stderr = evidence / "oracle-import.stdout.log", evidence / "oracle-import.stderr.log"
    receipt = dict(schema="pr158-controller-oracle-import-v1", status="pending",
                   materialized_directory=str(directory), source_root=str(repo),
                   oracle_sha256=sha((directory / "effects_oracle.py").read_bytes()),
                   probe_sha256=sha(code.encode()), isolated_interpreter=True,
                   run_name="pr158_oracle_import_preflight", service_started=False, compiler_started=False)
    try:
        with stdout.open("xb") as out, stderr.open("xb") as err:
            result = subprocess.run(command, cwd=repo, stdout=out, stderr=err,
                                    check=False, timeout=30)
        receipt["returncode"] = result.returncode
        require(result.returncode == 0, "materialized oracle import failed; see controller oracle-import logs")
        require(stdout.stat().st_size < 65536, "oracle import receipt is unexpectedly large")
        observed = json.loads(stdout.read_bytes())
        require(observed["status"] == "passed" and observed["root"] == str(repo),
                "oracle import did not verify the selected checkout")
        receipt.update(status="passed", sources=observed["sources"])
    except Exception as error:
        receipt.update(status="failed", error=type(error).__name__ + ": " + str(error))
        raise
    finally:
        receipt["logs"] = {path.name: dict(bytes=path.stat().st_size,
                                           sha256=sha(path.read_bytes()))
                           for path in (stdout, stderr) if path.exists()}
        (evidence / "oracle-import.json").write_bytes(encoded(receipt))
    return receipt


def added_controls(original, generated, production_paths):
    """Fictional receipts only: no child processes, /proc reads, builds or sockets."""
    class ReachedProductBlobs(Exception):
        pass

    candidate = "a" * 40
    product_parents, intermediate_parents = [INTERMEDIATE], [BASE]
    delta = list(PRODUCT_DELTA)
    statuses = {path: "A" for path in TRACKED} | {MANIFEST: "M"}
    tree = ast.parse(generated)
    prepare = next(item for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "Study"
                   for item in node.body if isinstance(item, ast.FunctionDef) and item.name == "prepare")
    namespace = dict(re=re, os=SimpleNamespace(environ={}), require=require,
                     PRODUCT_PATHS=production_paths, PRODUCT_COMMIT=PRODUCT, REUSE_FILES=TRACKED,
                     INTERMEDIATE_COMMIT=INTERMEDIATE, INTERMEDIATE_TREE=INTERMEDIATE_TREE, D2_DELTA=PRODUCT_DELTA)
    exec(compile(ast.Module(body=[prepare], type_ignores=[]), "<fictional-prepare>", "exec"), namespace)

    def fake_git(label, *args):
        if label.startswith("product-blob-"):
            raise ReachedProductBlobs
        return {
            "checkout-head": candidate,
            "candidate-paths": "\n".join([*production_paths, *TRACKED, MANIFEST]),
            "study-only-paths": "\n".join(status + "\t" + path for path, status in statuses.items()),
            "product-paths": "\n".join([*production_paths, MANIFEST]),
            "product-parent": "\n".join("parent " + value for value in product_parents),
            "intermediate-parent": "\n".join("parent " + value for value in intermediate_parents),
            "intermediate-tree": INTERMEDIATE_TREE,
            "d2-only-paths": "\n".join(delta),
            "product-tree": PRODUCT_TREE,
        }[label]

    fake = SimpleNamespace(args=SimpleNamespace(candidate=candidate),
        plan=dict(base=BASE, dispatch_id_product=PRODUCT, product_tree=PRODUCT_TREE,
                  embedded_driver_source=dict(commit="b" * 40)),
        git=fake_git, command=lambda *args, **kwargs: b"")
    def run_prepare():
        try:
            namespace["prepare"](fake)
        except ReachedProductBlobs:
            return True
        except RuntimeError:
            return False
        raise RuntimeError("fictional preparation did not stop before production blob reads")

    require(run_prepare(), "valid fixed chain/study files rejected")
    for changes in ({**statuses, TRACKED[0]: "M"}, {**statuses, "Cargo.toml": "M"},
                    {path: value for path, value in statuses.items() if path != TRACKED[1]},
                    {**statuses, MANIFEST: "D"}):
        prior, statuses = statuses, changes
        require(not run_prepare(), "invalid candidate file delta accepted")
        statuses = prior
    product_parents = [BASE]
    require(not run_prepare(), "D2 original-parent shortcut accepted")
    product_parents = [INTERMEDIATE, BASE]
    require(not run_prepare(), "D2 merge accepted")
    product_parents, intermediate_parents = [INTERMEDIATE], [BASE, PRODUCT]
    require(not run_prepare(), "D1 merge accepted")
    intermediate_parents, delta = [BASE], [*PRODUCT_DELTA, "Cargo.toml"]
    require(not run_prepare(), "extra D2 product file accepted")

    def sample_fixture(source, rollup):
        events = []
        values = ["0"] * 40
        values[11], values[12], values[19], values[36] = "3", "2", "10", "0"
        stat = "101 (server) " + " ".join(values)
        texts = {"/proc/101/status": "VmRSS: 123 kB\nVmHWM: 200 kB\nThreads: 2\n",
                 "/proc/101/smaps_rollup": rollup, "/proc/101/stat": stat,
                 "/proc/101/task/101/stat": stat, "/proc/101/task/101/comm": "server\n",
                 "/proc/101/task/102/stat": stat, "/proc/101/task/102/comm": "nazo-io-0\n"}
        class FakePath:
            def __init__(self, value):
                self.value = value
            def __truediv__(self, value):
                return FakePath(self.value + "/" + value)
            @property
            def name(self):
                return self.value.rsplit("/", 1)[-1]
            def read_text(self):
                events.append(("read", self.value))
                return texts[self.value]
            def iterdir(self):
                events.append(("list", self.value))
                return [FakePath("/proc/101/task/101"), FakePath("/proc/101/task/102")]
        def cpu(clock):
            events.append(("cpu_clock", clock))
            return 100000
        env = dict(Path=FakePath, time=SimpleNamespace(clock_gettime_ns=cpu), require=require,
                   os=SimpleNamespace(sched_getaffinity=lambda pid: {0}, sysconf=lambda key: 100),
                   physical_cpu=lambda cpu: "package0/core0")
        node = next(n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name == "sample")
        exec(compile(ast.Module(body=[node], type_ignores=[]), "<fictional-sample>", "exec"), env)
        return env["sample"](101), events
    rollup = "Rss: 123 kB\nPss: 100 kB\nPss_Anon: 60 kB\nPss_File: 40 kB\nPss_Shmem: 0 kB\nSwap: 0 kB\nVmFlags: rd wr\nBad: no kB\n"
    for missing in (False, True):
        fixture = rollup.replace("Pss_File: 40 kB\n", "") if missing else rollup
        before, reads_before = sample_fixture(original, fixture)
        after, reads_after = sample_fixture(generated, fixture)
        extra = {key: after.pop(key) for key in tuple(after) if key.startswith("smaps_rollup_")}
        require(before == after and reads_before == reads_after, "snapshot reads/order/original fields changed")
        require(extra["smaps_rollup_kib"]["Pss"] == 100
                and extra["smaps_rollup_kib"]["Swap"] == 0
                and "Bad" not in extra["smaps_rollup_kib"], "numeric kB fields were not preserved")
        require(extra["smaps_rollup_missing_fields"] == (["Pss_File"] if missing else []),
                "missing memory classification did not remain descriptive")
    return dict(candidate_positive=1, candidate_rejected=8,
                smaps_positive=2, smaps_read_and_clock_sequences_equal=True,
                scope="Fictional metadata/snapshot controls; no product acceptance")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--candidate")
    parser.add_argument("--check-plan", action="store_true")
    args = parser.parse_args()
    repo = args.repo.resolve()
    executing = verify_execution_path(repo, __file__)
    execution_controls = execution_path_controls(repo)
    pins = json.loads((repo / PREFIX / "pins.json").read_text())
    tracked = None if args.check_plan else verify_tracked(repo, args.candidate or "")
    if tracked is not None:
        require(sha(executing.read_bytes()) == tracked[PREFIX + "run.py"]["sha256"],
                "executing wrapper bytes differ from the verified candidate")
    bodies = load_inputs(repo, pins, fetch=not args.check_plan)
    generated, proof, diff = generate(bodies, pins)
    require(proof == pins["proof"], "function preservation proof changed")
    require({name: sha(body) for name, body in generated.items()} == pins["generated_sha256"],
            "generated controller/plan identity changed")
    require(sha(diff) == pins["generated_diff_sha256"], "generated diff changed")
    controls = chain_controls()
    layout_controls = materialized_layout_controls(repo)
    additional = added_controls(bodies["study.py"].decode(), generated["study.py"].decode(),
                                tuple(pins["product_blobs"]))
    with tempfile.TemporaryDirectory(dir=repo / "research", prefix=".pr158-c-d2-") as temporary:
        directory = verify_materialized_layout(repo, temporary)
        for name, body in generated.items():
            (directory / name).write_bytes(body)
        receipt = dict(schema=SCHEMA, identity=IDENTITY, inputs=pins["inputs"],
                       generated_sha256=pins["generated_sha256"], proof=proof,
                       observation_delta=OBSERVATION, chain_controls=controls,
                       execution_path_controls=execution_controls,
                       materialized_layout_controls=layout_controls,
                       added_controls=additional, tracked=tracked)
        if args.check_plan:
            evidence = directory / "import-preflight"
        else:
            require(args.work and args.output and args.candidate, "work/output/candidate required")
            evidence = args.output.resolve().with_name(args.output.name + "-controller")
            require(repo not in evidence.parents and evidence != repo, "controller evidence must be outside checkout")
        evidence.mkdir(parents=True, exist_ok=False)
        (evidence / "reuse.json").write_bytes(encoded(receipt))
        (evidence / "generated.diff").write_bytes(diff)
        (evidence / "plan.json").write_bytes(generated["plan.json"])
        receipt["oracle_import"] = oracle_import_preflight(repo, directory, evidence)
        (evidence / "reuse.json").write_bytes(encoded(receipt))
        if args.check_plan:
            print(json.dumps(dict(event="reuse-plan-check", proof=proof,
                                 chain_controls=controls, execution_path_controls=execution_controls,
                                 materialized_layout_controls=layout_controls,
                                 oracle_import=dict(status=receipt["oracle_import"]["status"],
                                     source_names=sorted(receipt["oracle_import"]["sources"]),
                                     service_started=False, compiler_started=False),
                                 added_controls=additional)), flush=True)
            return subprocess.run([sys.executable, str(directory / "study.py"), "--check-plan"], check=False).returncode
        print(json.dumps(dict(event="reuse-controller-frozen", evidence=str(evidence), proof=proof)), flush=True)
        return subprocess.run([sys.executable, str(directory / "study.py"), "--repo", str(repo),
            "--work", str(args.work.resolve()), "--output", str(args.output.resolve()),
            "--candidate", args.candidate], check=False).returncode


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        # A native Git/materialization failure must remain distinguishable from
        # a product build, oracle, or measured-window failure.
        if "--check-plan" not in sys.argv and "--output" in sys.argv:
            try:
                output = Path(sys.argv[sys.argv.index("--output") + 1]).resolve()
                evidence = output.with_name(output.name + "-controller")
                evidence.mkdir(parents=True, exist_ok=True)
                with (evidence / "failure.json").open("xb") as stream:
                    stream.write(encoded(dict(schema=SCHEMA, status="controller_reuse_failed",
                        identity=IDENTITY, error=type(error).__name__ + ": " + str(error))))
            except (IndexError, OSError):
                pass
        raise
