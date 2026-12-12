#!/usr/bin/env python3
"""Read fixed actual gate failures and passes without executing products."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent

def need(value, message):
    if not value:
        raise ValueError(message)

def read(path):
    return json.loads(path.read_text())

def pin(path):
    data = path.read_bytes()
    return dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    summary = []
    for artifact in read(HERE/"inputs.json"):
        directory = out/str(artifact["id"])
        command = [sys.executable, "-B", str(HERE/"download.py"),
                   "--id",str(artifact["id"]),"--run","48911788108",
                   "--head","950d52333cd4e7778e771336f53a8f8b29d9a3bd",
                   "--bytes",str(artifact["bytes"]),"--sha256",artifact["sha256"],
                   "--output",str(directory)]
        subprocess.run(command, check=True)
        root = directory/"archive"
        inventory = read(root/"inventory.json")
        need(inventory["all_owned_stages_quiescent"] is True, "unproven process cleanup")
        for name, row in inventory["files"].items():
            path = root/name
            need(path.resolve().is_relative_to(root) and not path.is_symlink(), "invalid inventory path")
            need(pin(path) == row, "raw inventory mismatch: "+name)
        expected = set(inventory["files"]) | {"inventory.json"}
        if (root/"wrapper-result.json").exists():
            expected.add("wrapper-result.json")
        need({p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()} == expected,
             "extra/missing raw files")
        execution = read(root/"execution.json")
        item = dict(artifact=artifact, inventory=pin(root/"inventory.json"),
                    raw_files=len(inventory["files"]), products_executed=0,
                    execution=execution)
        if (root/"wrapper-result.json").exists():
            item["wrapper"] = read(root/"wrapper-result.json")
        summary.append(item)
        print("TS_GATE_RECEIPT "+json.dumps(item,sort_keys=True),flush=True)
        for path in sorted(root.rglob("case-execution.json")):
            print("TS_GATE_CASE "+json.dumps(dict(artifact=artifact["id"],path=path.relative_to(root).as_posix(),
                                                  record=read(path)),sort_keys=True),flush=True)
        for path in sorted(root.rglob("checks.jsonl")):
            checks = [json.loads(line) for line in path.read_text().splitlines()]
            print("TS_GATE_PROBES "+json.dumps(dict(artifact=artifact["id"],
                  path=path.relative_to(root).as_posix(),count=len(checks),
                  failed=[row for row in checks if not row["passed"]]),sort_keys=True),flush=True)
        for path in sorted(root.rglob("*.log")):
            raw = path.read_text(errors="replace").splitlines()
            # Preserve every actual test result, error, panic and its context.
            selected = set()
            compiler_errors = []
            for index,line in enumerate(raw):
                if line.lstrip().startswith("{"):
                    try:
                        message = json.loads(line)
                    except json.JSONDecodeError:
                        message = {}
                    if message.get("reason") == "compiler-message" and message.get("message", {}).get("level") == "error":
                        error = message["message"]
                        compiler_errors.append(dict(number=index+1,code=error.get("code"),rendered=error.get("rendered")))
                    continue
                if line.startswith("error") or any(word in line for word in ("error[E", "Error:", "panicked", "assertion failed", "test result:", "test protocol::", "test timeseries_cluster::", "test commands::timeseries::", "test transaction::", "running 0 tests")):
                    selected.update(i for i in range(max(0,index-3),min(len(raw),index+9)) if not raw[i].lstrip().startswith("{"))
            if compiler_errors:
                print("TS_GATE_COMPILER_ERRORS "+json.dumps(dict(artifact=artifact["id"],path=path.relative_to(root).as_posix(),errors=compiler_errors),sort_keys=True),flush=True)
            if selected:
                print("TS_GATE_LOG "+json.dumps(dict(artifact=artifact["id"],path=path.relative_to(root).as_posix(),
                      body=pin(path),selected_lines=[dict(number=index+1,text=raw[index]) for index in sorted(selected)],
                      complete_original_body_retained=True),sort_keys=True),flush=True)
    (out/"review.json").write_text(json.dumps(dict(complete=True,artifacts=summary,products_executed=0),
                                                    indent=2,sort_keys=True)+"\n")
    print("TS_GATE_READ_COMPLETE "+json.dumps(dict(complete=True,artifacts=len(summary),products_executed=0)),flush=True)

if __name__ == "__main__":
    main()
