#!/usr/bin/env python3
"""Prepare an existing-rlib link command, or read small probe JSONL; never run it.

core/deps/control are separate, fresh processes. No prewarm, subtraction, or
reclassification of the original failed zero-live resource policy is allowed.
Phase = round*10 + operation: core 1=new/2=drop; deps 1=ahash-new,
2=ahash-drop, 3=empty-ArcSwapOption-new, 4=ArcSwapOption-drop. Control phase=91.
The fixed ledger survives worker/TLS exits and follows tagged pointers across
threads. Its summaries do not count untagged thread harness allocations.
"""
import argparse
import hashlib
import json
from pathlib import Path


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def plan(args):
    source = Path(__file__).with_suffix(".rs").resolve()
    log = args.parent_results / "build/stdout.log"
    selected, directories = {}, set()
    for line in log.read_text().splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue  # This is the original mixed Cargo-vv log, not a JSON feed.
        if event.get("reason") != "compiler-artifact":
            continue
        for name in event["filenames"]:
            path = Path(name)
            if path.suffix in (".rlib", ".rmeta", ".so"):
                directories.add(str(path.parent))
        crate = event["target"]["name"]
        if crate in ("nazo_state", "ahash", "arc_swap"):
            rlibs = [Path(p) for p in event["filenames"] if p.endswith(".rlib")]
            assert len(rlibs) == 1 and rlibs[0].is_file(), crate
            assert crate not in selected, f"ambiguous artifact: {crate}"
            selected[crate] = dict(path=str(rlibs[0]), sha256=digest(rlibs[0]),
                                   package_id=event["package_id"], features=event["features"],
                                   profile=event["profile"], fresh=event["fresh"])
    assert set(selected) == {"nazo_state", "ahash", "arc_swap"}
    assert "runtime-rng" in selected["ahash"]["features"]
    assert "search" in selected["nazo_state"]["features"]
    assert all(x["profile"]["opt_level"] == "0" for x in selected.values())
    output = args.output.resolve()
    command = [str(args.rustc.resolve()), "--edition=2024", "--crate-name",
               "pr158_f_ownership_probe", str(source), "-C", "opt-level=0",
               "-C", "debuginfo=0", "-C", "codegen-units=128", "-C", "lto=off"]
    for crate, info in sorted(selected.items()):
        command += ["--extern", f"{crate}={info['path']}"]
    for directory in sorted(directories):
        command += ["-L", f"dependency={directory}"]
    command += ["-o", str(output)]
    return dict(schema="f-ownership-probe-plan-v1", source=str(source),
                source_sha256=digest(source), cargo_log=str(log),
                cargo_log_sha256=digest(log), dependencies=selected, command=command,
                runs=[[str(output), mode] for mode in ("control", "core", "deps")],
                scope="existing parent dependencies only; no product rebuild; original gate remains failed")


def read(args):
    modes = {}
    for path in args.logs:
        rows = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
        assert rows and all(r["schema"] == "f-ownership-probe-v1" for r in rows)
        mode = rows[0]["mode"]
        assert mode not in modes and all(r["mode"] == mode for r in rows)
        assert len({r["pid"] for r in rows}) == 1
        assert all(not r["ledger_error"] for r in rows)
        for row in rows:
            live = [r for r in row["records"] if r["alive"]]
            assert row["live_allocations"] == len(live)
            assert row["live_bytes"] == sum(r["size"] for r in live)
            assert len({r["address"] for r in live}) == len(live)
        modes[mode] = rows
    assert set(modes) == {"control", "core", "deps"}
    assert len({rows[0]["pid"] for rows in modes.values()}) == 3
    control = modes["control"]
    assert len(control) == 2 and control[0]["live_bytes"] == 4096
    assert [r["round"] for r in control] == [1, 2]
    assert [r["label"] for r in control] == ["owner_joined_box_retained", "different_thread_joined_box_freed"]
    assert control[1]["live_allocations"] == control[1]["live_bytes"] == 0
    first, last = control[0]["records"], control[1]["records"]
    assert len(first) == len(last) == 1 and first[0]["phase"] == last[0]["phase"] == 91
    assert first[0]["size"] == last[0]["size"] == 4096 and first[0]["align"] == last[0]["align"]
    assert first[0]["address"] == last[0]["address"] and first[0]["alive"] and not last[0]["alive"]
    for mode in ("core", "deps"):
        assert [r["round"] for r in modes[mode]] == [1, 2, 3]
        assert all(r["label"] == "worker_joined" for r in modes[mode])
    return dict(schema="f-ownership-probe-review-v1", ledger_control_passed=True,
                observations=modes,
                scope="pointer/phase/join attribution only; no subtraction; original zero-live gate remains failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    prepare = commands.add_parser("plan")
    prepare.add_argument("--parent-results", type=Path, required=True)
    prepare.add_argument("--rustc", type=Path, required=True)
    prepare.add_argument("--output", type=Path, required=True)
    reader = commands.add_parser("read")
    reader.add_argument("logs", type=Path, nargs=3)
    args = parser.parse_args()
    print(json.dumps(plan(args) if args.mode == "plan" else read(args), indent=2))
