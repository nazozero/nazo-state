"""Build cp_gate.rs in both checkouts as an example with --features persistence.
Run: python3 checkpoint_fault.py BASELINE_EXAMPLE CANDIDATE_EXAMPLE DISK_DIRECTORY
"""
import argparse
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time


def probe(base, candidate, injector, directory, mode, phase, outcome):
    subprocess.run([base, mode, "seed"], cwd=directory, check=True)
    env = dict(os.environ, PHASE=phase, LD_PRELOAD=str(injector))
    if outcome == "eio":
        env["EIO_AT_CLEANUP"] = "1"
    if outcome == "kill":
        env["KILL_AT_ACK"] = "1"
    child = subprocess.Popen([candidate, mode, "probe"], cwd=directory, env=env)
    try:
        if outcome == "kill":
            ack = directory / "acked"
            deadline = time.monotonic() + 10
            while not ack.exists():
                if child.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("writer did not acknowledge while cleanup was paused")
                time.sleep(.01)
            child.kill()
        result = child.wait(timeout=10)
        if result != (-signal.SIGKILL if outcome == "kill" else 0):
            raise RuntimeError(f"probe exited {result}")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
    subprocess.run([base, mode, "verify"], cwd=directory, check=True)
    print(mode, phase, outcome, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["baseline", "candidate", "directory"]:
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.directory) as work:
        root = Path(work).resolve()
        injector = root / "retire.so"
        subprocess.run(["cc", "-O2", "-shared", "-fPIC", Path(__file__).with_name("retire.c"),
                        "-ldl", "-o", injector], check=True)
        for mode in ["write", "sync"]:
            for phase in ["unlink", "dir"]:
                for outcome in ["ok", "eio", "kill"]:
                    with tempfile.TemporaryDirectory(dir=root) as temp:
                        probe(args.baseline.resolve(), args.candidate.resolve(), injector,
                              Path(temp), mode, phase, outcome)
