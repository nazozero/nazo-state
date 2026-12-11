#!/usr/bin/env python3
"""Bounded, read-only source/fixture checks; does not compile or measure."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import subprocess

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
ARCHITECTURE = "fcc83e90960a2a588eda794d59a133e05526d23f"
SOURCE = "crates/nazo-state-server/src/timeseries_cluster.rs"
COMMON = "crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs"
CONTRACT_TESTS = "crates/nazo-state-server/src/timeseries_cluster/binding_contract_tests.rs"
PREFIX = "research/pr158-session-g/ts-bind-20261211/"
MANIFEST = "docs/convergence/source-manifest.json"
FILES = [SOURCE, COMMON, CONTRACT_TESTS] + [PREFIX + x for x in (
    "README.md", "ci-contract.json", "static-review.json", "parent_alias_counterexample.rs",
    "prepare_parent_tests.py", "static_preflight.py")]


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def compact(text):
    # Preserve string contents while ignoring only formatter whitespace.
    return re.sub(r'"(?:\\.|[^"\\])*"|\s+',
                  lambda m: m.group() if m.group().startswith('"') else "", text)


def query_body(text, start):
    a = text.index("let _user = User::enter", start)
    b = text.index("client.wake();", a) + len("client.wake();")
    return compact(text[a:b])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    root, output = args.repo.resolve(), args.output.resolve()
    if output.exists() or output.is_relative_to(root):
        raise SystemExit("Use a new external output path")
    checks = []
    def check(name, value):
        checks.append({"check": name, "passed": bool(value)})
        if not value:
            raise AssertionError(name)
    head = git(root, "rev-parse", "HEAD").decode().strip()
    check("direct frozen base or its direct candidate", head == BASE or git(root, "rev-parse", "HEAD^").decode().strip() == BASE)
    old = git(root, "show", f"{BASE}:{SOURCE}").decode()
    now = (root / SOURCE).read_text()
    check("architecture TS source unchanged by A's minimal test fix", old.encode() == git(root, "show", f"{ARCHITECTURE}:{SOURCE}"))
    a = old.index("struct Budget {"); b = old.index("pub(crate) struct Pending", a)
    aa = now.index("struct Budget {"); bb = now.index("pub(crate) struct Pending", aa)
    check("Task fields and Budget exact parent bytes", old[a:b] == now[aa:bb])
    check("pre-executor TS source prefix exact", old[:old.index("type Execute =")] == now[:now.index("// Keep the runtime source")])
    modules = "\n#[cfg(test)]\nmod bind_tests;\n#[cfg(test)]\nmod binding_contract_tests;\n"
    check("declared candidate test modules only", now.endswith(modules))
    check("query and transport suffix exact parent bytes", old[old.index("fn remaining("):] == now[:-len(modules)][now.index("fn remaining("):])
    old_query = query_body(old, old.index("pub(crate) fn bind"))
    new_query = query_body(now, now.index("impl<E: EngineSource + Send + Sync> Executor"))
    old_query = old_query.replace(".with_waiters(&shared)", ".with_waiters(shared)")
    old_query = old_query.replace("enter(&shared.clients,&client,", "enter(&shared.clients,client,")
    old_query = old_query.replace("shared.tracking.enter(&client,false)", "shared.tracking.enter(client,false)")
    old_query = old_query.replace("task.version,)", "task.version)")
    check("with_engine query body exact modulo three borrow depths and formatting", old_query == new_query)
    signature = "pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>("
    check("publicly shared bind signature unchanged", compact(old[old.index(signature):old.index('#[cfg(feature = "cluster")]', old.index(signature))]) == compact(now[now.index(signature):now.index('#[cfg(feature = "cluster")]', now.index(signature))]))
    check("warm dispatch borrows binding", "let Some(binding) = self.binding.get() else" in now)
    check("binding clone occurs exactly once in queue creation", now.count("binding.clone()") == 1 and now.index("if queue.is_none()") < now.index("binding.clone()") < now.index("*queue = Some(send)"))
    check("receiver reuses the original allocation site", "let receive = Arc::new((Mutex::new(receive), binding.clone()));" in now)
    check("four workers and original queue bound", "for index in 0..4" in now and "mpsc::sync_channel::<Task>(64)" in now)
    check("existing source Arc is downgraded and unsized", "let source: Weak<dyn Executor> = Arc::<E>::downgrade(db);" in now)
    bind_body = now[now.index(signature):now.index("impl<E: EngineSource + Send + Sync> Executor")]
    check("bind introduces no Arc adapter allocation or strong clone", "Arc::new" not in bind_body and ".clone()" not in bind_body)
    check("Task is owned inside weak-upgrade lifetime boundary", "fn execute(&self, task: Task)" in now and "db.execute(&task, &shared, &client);" in now)
    common = (root / COMMON).read_text()
    check("nine common lifecycle/resource probes", common.count("#[test]") == 9)
    check("common suite waits for post-Budget Arc destruction", "bytes.load(Ordering::Acquire) == 0 && Arc::strong_count(&bytes) == 1" in common)
    check("isolated missing-settings coverage retained", "fn missing_settings_drops_tasks_while_source_and_client_remain_alive" in common)
    check("two candidate-private contract probes", (root / CONTRACT_TESTS).read_text().count("#[test]") == 2)
    fixture = (root / (PREFIX + "parent_alias_counterexample.rs")).read_text()
    check("parent witness uses real original bind after old settings prefix", "coordinator.settings.set(Arc::downgrade(&a))" in fixture and "bind(&db_b, &b).unwrap()" in fixture and "drop(db_a);" in fixture)
    for name in ("prepare_parent_tests.py", "static_preflight.py"):
        ast.parse((root / (PREFIX + name)).read_text()); check(f"Python syntax: {name}", True)
    before = json.loads(git(root, "show", f"{BASE}:{MANIFEST}"))
    after = json.loads((root / MANIFEST).read_text())
    check("manifest metadata inherited unchanged", {k:v for k,v in before.items() if k != "files"} == {k:v for k,v in after.items() if k != "files"})
    changed = set(FILES)
    check("all untouched manifest entries inherited exactly", all(after["files"].get(k) == v for k,v in before["files"].items() if k not in changed))
    check("no undeclared manifest entries", set(after["files"]) == set(before["files"]) | changed)
    files = {}
    for name in FILES:
        data = (root / name).read_bytes()
        files[name] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        check(f"incremental manifest hash: {name}", after["files"].get(name) == files[name])
    diff = set(git(root, "diff", BASE, "--name-only").decode().splitlines())
    untracked = set(git(root, "ls-files", "--others", "--exclude-standard").decode().splitlines())
    check("only declared product/tests/research/manifest changed", diff | untracked == set(FILES) | {MANIFEST})
    subprocess.run(["git", "-C", str(root), "diff", "--check", BASE], check=True)
    check("Git diff whitespace check", True)
    record = {"schema":"session-g.ts-bind.static-preflight.v1", "base":BASE,
              "architecture_review_base":ARCHITECTURE, "head":head, "checks":checks,
              "files":files, "compiled":False, "measured":False,
              "actual_layout_or_allocation_benefit_verified":False}
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps({"checks_passed":len(checks), "output":str(output), "compiled":False, "measured":False}))


if __name__ == "__main__":
    main()
