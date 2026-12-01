"""Build or measure the fixed #81 native Memory throughput/CPU panel on Linux."""
import argparse
import fcntl
import hashlib
import json
import os
import pathlib
import platform
import shutil
import statistics
import subprocess
import tarfile
import tempfile

BASE = "ce9613752e4dcde5eaca050302e612e53300a7e2"
CAND = "89df60b57653f0ac139e5770e752e524cf85a49d"
DRIVER = "e415f99c3fabf3be7447dedacc452445a31a707df5572d9a755f8d889ae90880"
LOCK = "9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02"
OPERATIONS = {"get": 25_000_000, "update": 25_000_000, "tx2": 5_000_000}
EXPECTED = {"get": 523_776, "update": 25_523_776, "tx2": 10_523_776}
ROUNDS = 6


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(*argv):
    return subprocess.check_output(argv, text=True).strip()


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def build(args):
    receipt = {
        "driver_sha256": sha(args.driver),
        "driver_source": "bbdb8121e89a28ead95422bfda134c0030f6f1a7:research/cli-pipe/admission/ordinary_cost.rs",
        "rustc": output("rustc", "+1.100.0", "-vV"),
        "cargo": output("cargo", "+1.100.0", "--version"),
        "host_kernel": platform.release(),
        "arch": platform.machine(),
        "arms": {},
    }
    assert receipt["driver_sha256"] == DRIVER
    assert "release: 1.100.0" in receipt["rustc"]
    with tempfile.TemporaryDirectory(dir=args.build_root) as scratch:
        checkout = pathlib.Path(scratch) / "source"
        for arm, ref in [("baseline", BASE), ("candidate", CAND)]:
            checkout.mkdir()
            archive = ["git", "-C", str(args.repo), "archive", ref, "Cargo.toml", "Cargo.lock",
                       "src", "README.md", "crates", "rust-toolchain.toml"]
            with subprocess.Popen(archive, stdout=subprocess.PIPE) as proc:
                with tarfile.open(fileobj=proc.stdout, mode="r|") as tar:
                    tar.extractall(checkout, filter="data")
                assert proc.wait() == 0
            assert sha(checkout / "Cargo.lock") == LOCK
            examples = checkout / "examples"
            examples.mkdir()
            shutil.copyfile(args.driver, examples / "ordinary_cost.rs")
            target = pathlib.Path(scratch) / ("target-" + arm)
            command = ["cargo", "+1.100.0", "build", "--offline", "--release", "--locked",
                       "--features", "persistence", "--example", "ordinary_cost", "-j2"]
            env = {**os.environ, "CARGO_TARGET_DIR": str(target), "CARGO_INCREMENTAL": "0"}
            with (args.directory / (arm + "-build.log")).open("w") as log:
                subprocess.run(command, cwd=checkout, env=env, stdout=log,
                               stderr=subprocess.STDOUT, check=True)
            binary = args.directory / (arm + "-bin")
            shutil.copy2(target / "release/examples/ordinary_cost", binary)
            receipt["arms"][arm] = {
                "source": ref, "tree": output("git", "-C", str(args.repo), "rev-parse", ref + "^{tree}"),
                "lock_sha256": LOCK, "elf_sha256": sha(binary), "elf_bytes": binary.stat().st_size,
                "rustflags": env.get("RUSTFLAGS"), "command": command,
            }
            shutil.rmtree(checkout)
    save(args.directory / "native-identity.json", receipt)


def measure(args):
    identity = json.loads((args.directory / "native-identity.json").read_text())
    for arm, values in identity["arms"].items():
        assert sha(args.directory / (arm + "-bin")) == values["elf_sha256"]
    assert args.cpu in os.sched_getaffinity(0)
    rows = []
    with open(args.lock, "a") as file:
        fcntl.flock(file, fcntl.LOCK_EX)
        with (args.directory / "native-raw.jsonl").open("x") as raw:
            for rep in range(1, ROUNDS + 1):
                arms = ["baseline", "candidate"] if rep % 2 else ["candidate", "baseline"]
                for op, n in OPERATIONS.items():
                    for position, arm in enumerate(arms, 1):
                        command = ["taskset", "-c", str(args.cpu), str(args.directory / (arm + "-bin")), op]
                        observation = json.loads(output(*command))
                        assert observation["n"] == n and observation["checksum"] == EXPECTED[op]
                        assert observation["cpu_ns"] > 0 and observation["wall_ns"] > 0
                        row = {"round": rep, "operation": op, "position": position,
                               "arm": arm, "guest_cpu": args.cpu, **observation}
                        raw.write(json.dumps(row) + "\n")
                        raw.flush()
                        rows.append(row)
    ratios = {}
    for op in OPERATIONS:
        paired = []
        for rep in range(1, ROUNDS + 1):
            pair = {row["arm"]: row for row in rows if row["operation"] == op and row["round"] == rep}
            old, new = pair["baseline"], pair["candidate"]
            paired.append({"round": rep, "throughput": old["wall_ns"] / new["wall_ns"],
                           "cpu_op": new["cpu_ns"] / old["cpu_ns"]})
        ratios[op] = {"pairs": paired, "median": {
            metric: statistics.median(row[metric] for row in paired)
            for metric in ["throughput", "cpu_op"]}}
    save(args.directory / "native-ratios.json", ratios)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["build", "measure"])
    p.add_argument("--repo", type=pathlib.Path, default=pathlib.Path.cwd())
    p.add_argument("--directory", type=pathlib.Path, required=True)
    p.add_argument("--driver", type=pathlib.Path, default=pathlib.Path("ordinary_cost.rs"))
    p.add_argument("--build-root", type=pathlib.Path)
    p.add_argument("--cpu", type=int, default=0)
    p.add_argument("--lock", default="/tmp/nazo-state-round5-timing.lock")
    args = p.parse_args()
    args.directory = args.directory.resolve()
    args.directory.mkdir(exist_ok=True)
    (build if args.action == "build" else measure)(args)
