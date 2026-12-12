#!/usr/bin/env python3
"""One fresh process and one build child; retain Linux child resource usage."""
import argparse
import json
from pathlib import Path
import resource
import subprocess
import sys
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("a child command is required")
    if sys.platform != "linux":
        parser.error("Linux ru_maxrss units are required")

    # The outer controller creates a process group. This wrapper and its only
    # child retain that group so timeout/termination reaches the whole build.
    start = time.monotonic_ns()
    result = subprocess.run(command, check=False)
    wall = (time.monotonic_ns() - start) / 1e9
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    args.output.write_text(json.dumps(dict(
        wall_seconds=wall, user_seconds=usage.ru_utime,
        system_seconds=usage.ru_stime, max_rss_kib=usage.ru_maxrss,
        returncode=result.returncode,
    ), sort_keys=True) + "\n")
    # Preserve normal child exit codes; expose a raw negative signal returncode
    # in the receipt and use the conventional 128+signal wrapper exit status.
    return result.returncode if result.returncode >= 0 else 128 - result.returncode


if __name__ == "__main__":
    sys.exit(main())
