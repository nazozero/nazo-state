"""Deterministic inode accounting and a resident-data CPU calibration (Linux)."""
import argparse
import hashlib
import json
import os
import platform
import resource
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
HEADER = 24
BUCKET = 16
FORMAT = 24
B = 64


def component(rows, value_bytes):
    # Eight-byte key, no expiry. Entry framing is nine bytes.
    return BUCKET + rows * (9 + 8 + value_bytes)


class Trace:
    """Canonical names are the only counted references after each successful ACK."""
    def __init__(self):
        self.heads = list(range(B))
        self.objects = {i: {i: BUCKET} for i in range(B)}
        self.next_id = B
        self.written = self.retired = self.commits = 0

    def size(self, obj_id):
        return HEADER + sum(self.objects[obj_id].values())

    def step(self, members):
        obj = self.next_id
        self.next_id += 1
        self.objects[obj] = members
        self.written += self.size(obj)
        superseded = {self.heads[b] for b in members}
        for b in members:
            self.heads[b] = obj
        unreachable = superseded.difference(self.heads)
        for old in unreachable:
            self.retired += self.size(old)
            del self.objects[old]
        self.commits += 1

    def snap(self):
        reachable = set(self.heads)
        assert reachable == self.objects.keys()
        data = sum(self.size(obj) for obj in reachable)
        dead = sum(n for obj in reachable for b, n in self.objects[obj].items()
                   if self.heads[b] != obj)
        assert B * (HEADER + BUCKET) + self.written - self.retired == data
        return dict(commits=self.commits, cumulative_app_write_B=self.written,
                    cumulative_retired_inode_B=self.retired, stale_component_B=dead,
                    canonical_names_probed=B, work_name_unlink_attempts=B,
                    distinct_objs_read=len(reachable), clean_reopen_read_B=data + FORMAT)


def retention():
    trace = Trace()
    rows = {"initial": trace.snap()}
    trace.step({0: component(64, 4096), 1: component(1, 32)})
    rows["joint_large_hot_small_cold"] = trace.snap()
    trace.step({0: component(1, 32)})
    rows["shrink_hot_only"] = trace.snap()
    for _ in range(1000):
        trace.step({0: component(1, 32)})
    rows["after_1000_hot_only_updates"] = trace.snap()
    trace.step({1: component(1, 32)})
    rows["update_cold"] = trace.snap()
    return rows


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cpu_model():
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()


def run_codec(binary, samples):
    results = {}
    expected = {"sparse": HEADER + component(1, 32),
                "dense": HEADER + component(256, 32),
                "mixed": HEADER + component(64, 4096) + component(1, 32)}
    for case, size in expected.items():
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        output = subprocess.check_output([binary, case, str(samples)], text=True)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        stats = {"process_user_ms": round((after.ru_utime - before.ru_utime) * 1000, 3),
                 "process_sys_ms": round((after.ru_stime - before.ru_stime) * 1000, 3)}
        for line in output.splitlines():
            name, *values = line.split()
            vals = list(map(int, values))
            stats[name] = (dict(zip(["p50", "p95", "p99", "p999", "max"], vals, strict=True))
                           if len(vals) > 1 else vals[0])
        assert stats["image_bytes"] == size, (case, size, stats)
        results[case] = stats
    return results


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=HERE / "target/release/examples/cost")
    p.add_argument("--samples", type=int, default=5000)
    args = p.parse_args()
    cpus = sorted(os.sched_getaffinity(0))
    os.sched_setaffinity(0, [cpus[0]])
    binary = args.binary.resolve(strict=True)
    result = {
        "method": "release, fixed resident data, nearest rank; encode and decode each include drop",
        "platform": platform.platform(), "cpu_model": cpu_model(), "cpu_pin": cpus[0],
        "compiler": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "sha256": {"cost_binary": sha(binary), "format_rs": sha(HERE / "src/format.rs"),
                   "example_rs": sha(HERE / "examples/cost.rs"), "cost_py": sha(Path(__file__))},
        "samples_per_case": args.samples, "warmup_pairs": 100,
        "codec": run_codec(binary, args.samples),
        "logical_inode_accounting_B64": retention(),
    }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
