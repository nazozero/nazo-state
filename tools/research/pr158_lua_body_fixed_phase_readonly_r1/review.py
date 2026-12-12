#!/usr/bin/env python3
"""Read-only complete 108-cell verification and independent phase arithmetic."""
import argparse
from fractions import Fraction
import hashlib
import importlib.util
import json
from pathlib import Path
from statistics import median
import sys

def need(value, message):
    if not value:
        raise ValueError(message)

def read(path):
    return json.loads(path.read_text())

def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]

def pin(path):
    data = path.read_bytes()
    return dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())

def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True, allow_nan=False) + "\n")

def proc_kib(raw, key):
    found = [line.split() for line in raw.splitlines() if line.startswith(key + ":")]
    need(len(found) == 1 and found[0][2] == "kB", "raw memory key differs")
    return int(found[0][1])

def pair(a, b):
    blocks = [dict(block=i, baseline=x, candidate=y, difference=y-x,
                   ratio=float(Fraction(y, x)) if x > 0 and y >= 0 else None)
              for i, (x, y) in enumerate(zip(a, b))]
    ratio = [row["ratio"] for row in blocks]
    return dict(blocks=blocks, median_baseline=median(a), median_candidate=median(b),
                median_difference=median(row["difference"] for row in blocks),
                median_ratio=median(ratio) if all(x is not None for x in ratio) else None,
                higher_blocks=sum(y > x for x, y in zip(a, b)),
                lower_blocks=sum(y < x for x, y in zip(a, b)))

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    kit, root, output = (p.resolve() for p in (args.kit, args.archive, args.output))
    output.mkdir(parents=True, exist_ok=False)
    receipt = dict(complete=False, products_executed=0, helper="72e9658ac69d25a025407d50da779775ba702f8a",
                   artifact_id=16588281370, performance_accepted=False, p99_reportable=False)
    try:
        inventory = read(root/"inventory.json")
        need(inventory["raw_quiescent"] is True, "original raw process ownership was not verified")
        before = {}
        for relative, row in inventory["files"].items():
            path = root/relative
            need(path.resolve().is_relative_to(root) and not path.is_symlink(), "invalid archive path")
            actual = pin(path)
            need(actual == {key:row[key] for key in ("bytes","sha256")}, "original body inventory differs")
            before[relative] = actual
        need({p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
             == set(before) | {"inventory.json"}, "extra or missing original archive file")
        for name, row in read(kit/"source-pins.json").items():
            need(pin(kit/name) == row, "original frozen helper source differs")
        need(pin(kit/"source-pins.json")["sha256"] == "18714ccc9d447788317632a63825fb2ed60f87587920ca7d9a136f867094c44e",
             "source map identity differs")
        execution = read(root/"execution.json")
        need(execution["helper_head"] == receipt["helper"] and execution["complete"] is True
             and execution["failure"] is None and execution["product_builds_executed"] is False
             and execution["client_links_executed"] == 0
             and execution["runner"]["quiescent"] is True
             and execution["runner"]["exit_code"] == 0
             and execution["archive_policy"] == "quiescent_raw_and_receipts", "original execution incomplete")
        sys.path.insert(0, str(kit))
        spec = importlib.util.spec_from_file_location("fixed_author_verify", kit/"verify.py")
        verifier = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(verifier)
        actual_author = verifier.verify_panel(root/"raw/panel")
        need(actual_author == read(root/"paired-costs.json"), "original complete verifier result differs")
        order = read(root/"raw/panel/plan.json")["order"]
        cases = lines(root/"raw/panel/runs.jsonl")
        need(len(cases) == 108 and [row["cell"] for row in cases] == order, "108-cell roster/order differs")
        metrics = {}
        counts = dict(cells=0, steps=0, commands=0, checkpoints=0, acks=0)
        for row in cases:
            cell = row["cell"]
            directory = root/"raw/panel"/row["directory"]
            stdout = lines(directory/"client.stdout.jsonl")
            resources = lines(directory/"resources.jsonl")
            protocol = lines(directory/"protocol.jsonl")
            need(stdout[-1]["complete"] is True and len(resources) + 1 == len(stdout), "phase roster differs")
            counts["cells"] += 1
            counts["steps"] += len(stdout[-1]["records"])
            counts["commands"] += sum(step["completed_commands"] for step in stdout[-1]["records"])
            counts["checkpoints"] += len(stdout)
            counts["acks"] += sum(x["event"] == "ack_end" for x in protocol)
            values = {}
            previous = None
            for checkpoint in resources:
                phase = checkpoint["phase"]
                for owner in ("server", "client"):
                    sample = checkpoint[owner]
                    need(sample["clock_id"] == ((~sample["pid"] << 3) | 2), "raw Linux process clock differs")
                    for field, raw, key in (("rss_kib","status_raw","VmRSS"),
                                           ("pss_kib","smaps_raw","Pss"),
                                           ("hwm_kib","status_raw","VmHWM")):
                        value = proc_kib(sample[raw], key)
                        need(value == sample[field], "raw memory value differs")
                        values[phase+"/"+owner+"/"+field] = value
                    thread_lines = [line for line in sample["status_raw"].splitlines() if line.startswith("Threads:")]
                    need(len(thread_lines) == 1, "missing raw Threads")
                    values[phase+"/"+owner+"/threads"] = int(thread_lines[0].split()[1])
                    if previous is not None:
                        old = previous[owner]
                        need(sample["pid"] == old["pid"] and sample["start_ticks"] == old["start_ticks"], "PID changed")
                        values[phase+"/"+owner+"/checkpoint_cpu_ns"] = sample["cpu_ns"] - old["cpu_ns"]
                        values[phase+"/"+owner+"/checkpoint_elapsed_ns"] = sample["cpu_observed_ns"] - old["cpu_observed_ns"]
                        for field in ("rss_kib", "pss_kib", "threads"):
                            values[phase+"/"+owner+"/delta_"+field] = sample[field] - old[field]
                previous = checkpoint
            for step in stdout[-1]["records"]:
                values[step["name"]+"/driver/call_wall_ns"] = step["wall_ns"]
            for point in stdout:
                if point["boundary_wall_ns"] is not None:
                    values[point["phase"]+"/driver/boundary_wall_ns"] = point["boundary_wall_ns"]
            usage = row["children_usage"]
            for owner, left, right in (("client","before_client","after_client"),("server","after_client","after_server")):
                for field in ("utime","stime"):
                    values["lifetime/"+owner+"/"+field+"_ns"] = (usage[right][field] - usage[left][field])*1000000000
            values["startup/server/cpu_ns"] = row["server_ready"]["cpu_ns"]
            values["startup/client/cpu_ns"] = resources[0]["client"]["cpu_ns"]
            metrics[(cell["case_id"],cell["block"],cell["role"])] = values
        need(counts == dict(cells=108, steps=2322, commands=43461, checkpoints=2754, acks=2646), "frozen total counts differ")
        rows = []
        for summary in actual_author["comparisons"]:
            case, a, b = summary["case"], summary["baseline"], summary["candidate"]
            sample = metrics[(case,0,a)]
            need(set(sample) == set(summary["metrics"]), "independent metric roster differs")
            independent = {}
            for metric in sample:
                left = [metrics[(case,block,a)][metric] for block in range(3)]
                right = [metrics[(case,block,b)][metric] for block in range(3)]
                for block in range(3):
                    original = summary["metrics"][metric]["blocks"][block]
                    need(original["baseline"] == left[block] and original["candidate"] == right[block]
                         and original["difference"] == right[block]-left[block], "independent raw metric differs")
                # Integer process clocks and exact call wall times use rational ratios.
                independent[metric] = pair(left,right) if all(type(x) is int for x in left+right) else dict(
                    blocks=summary["metrics"][metric]["blocks"],
                    median_baseline=median(left), median_candidate=median(right),
                    median_difference=median(y-x for x,y in zip(left,right)),
                    median_ratio=summary["metrics"][metric]["median_ratio"],
                    higher_blocks=summary["metrics"][metric]["higher_blocks"],
                    lower_blocks=summary["metrics"][metric]["lower_blocks"])
            rows.append(dict(case=case,baseline=a,candidate=b,metrics=independent))
        save(output/"all-phase-paired-costs.json", rows)
        selected_suffixes = ("/driver/call_wall_ns","/driver/boundary_wall_ns",
                             "/server/checkpoint_cpu_ns","/client/checkpoint_cpu_ns",
                             "/server/rss_kib","/server/pss_kib","/server/threads")
        compact = []
        adverse = []
        for case in sorted({key[0] for key in metrics}):
            comparisons = [row for row in rows if row["case"] == case]
            wanted = sorted(metric for metric in comparisons[0]["metrics"]
                            if metric.endswith(selected_suffixes) or metric.startswith(("lifetime/","startup/")))
            for metric in wanted:
                item = dict(case=case,metric=metric,pairs={})
                for comparison in comparisons:
                    raw = comparison["metrics"][metric]
                    key = comparison["candidate"]+"/"+comparison["baseline"]
                    item["pairs"][key] = {key:raw[key] for key in ("median_baseline","median_candidate",
                        "median_difference","median_ratio","higher_blocks","lower_blocks")}
                compact.append(item)
                if all(item["pairs"][key]["higher_blocks"] == 3 for key in ("c0/p0","c0/p1")):
                    adverse.append(item)
        save(output/"compact-all-phases.json", compact)
        save(output/"all-three-higher-both-parents.json", adverse)
        for relative, identity in before.items():
            need(pin(root/relative) == identity, "read-only review changed original input")
        receipt.update(complete=True, counts=counts, original_verifier_exact=True,
                       all_phase_numeric_rows=len(compact), original_inventory=pin(root/"inventory.json"),
                       independent_all_metrics=True, no_cache_hit_inferred=True,
                       no_allocation_count_inferred=True, service_SIGKILL_retained=True)
        save(output/"review.json", receipt)
        # Each small line carries a complete case so the caller can read all phases without huge JSON lines.
        for case in sorted({row["case"] for row in compact}):
            print("FIXED_PHASE_CASE " + json.dumps(dict(case=case,rows=[row for row in compact if row["case"]==case]),
                                                   sort_keys=True,allow_nan=False), flush=True)
        print("FIXED_PHASE_REVIEW " + json.dumps(receipt,sort_keys=True),flush=True)
    except BaseException as error:
        receipt["failure"] = dict(type=type(error).__name__, message=str(error))
        save(output/"review.json", receipt)
        raise

if __name__ == "__main__":
    main()
