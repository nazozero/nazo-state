import os
from pathlib import Path
import os, sys, csv, struct, fcntl

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import run

r = Path(os.environ["OUT"])
disk = os.environ["DB_ROOT"]
with (r / "bench.lock").open("a+") as lock, (r / "rx-counts.csv").open("w") as f:
    w = csv.writer(f)
    w.writerow(
        [
            "policy",
            "depth",
            "op",
            "arm",
            "recv",
            "ingress_bytes",
            "recv_over_16k",
            "fdatasync",
            "n",
        ]
    )
    for policy, depth, op, n in [
        ("group", 16, "SET_NX", 256),
        ("group", 16, "MSET", 256),
        ("group", 1, "SET_NX", 32),
        ("group", 16, "INCR", 256),
        ("strict", 16, "SET_NX", 256),
    ]:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            for arm in ["base", "trial", "limited", "exclusive"]:
                p = r / f"rx-counter-{arm}"
                p.write_bytes(bytes(32))
                os.environ.update(LD_PRELOAD=os.environ["RX_HOOK"], N_RX_COUNT=str(p))
                run(
                    str(os.environ["RX_" + arm.upper()]),
                    False,
                    "sync",
                    op,
                    depth,
                    1,
                    n // depth,
                    disk,
                    policy,
                )
                counts = struct.unpack("4Q", p.read_bytes())
                w.writerow([policy, depth, op, arm, *counts, n])
                f.flush()
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
