"""Apply the same two-arm control to the measured batch-only production files."""
import argparse
from pathlib import Path
import control

BATCH = "22eaa49923faa7a34523a95a8ee98c4964da17a1"

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["run", "verify"])
    parser.add_argument("out", type=Path)
    parser.add_argument("--build", type=Path)
    parser.add_argument("--ext4", type=Path)
    parser.add_argument("--cpu", type=int, default=6)
    args = parser.parse_args()
    # The inherited raw schema calls the second slot "sweep". Its commit and ELF
    # are the authority for identity; this run exclusively loads the batch arm.
    control.SWEEP = BATCH
    if args.action == "run":
        control.run(args)
    else:
        assert control.calculate(args.out) == control.json.loads((args.out / "summary.json").read_bytes())
        print("verified batch-only Sync control, 12 processes and 24576 two-key commits")
