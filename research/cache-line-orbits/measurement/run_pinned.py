#!/usr/bin/env python3
"""Pin a command to one currently allowed guest CPU, without claiming isolation."""
import argparse
import os
import sys

parser = argparse.ArgumentParser()
parser.add_argument("--cpu", type=int, default=None)
parser.add_argument("command", nargs=argparse.REMAINDER)
args = parser.parse_args()
allowed = os.sched_getaffinity(0)
cpu = min(allowed) if args.cpu is None else args.cpu
if cpu not in allowed:
    parser.error(f"CPU {cpu} is outside the process affinity {sorted(allowed)}")
command = args.command[1:] if args.command[:1] == ["--"] else args.command
if not command:
    parser.error("a command is required after --")
os.sched_setaffinity(0, {cpu})
print(f"guest CPU affinity: {sorted(os.sched_getaffinity(0))}", file=sys.stderr)
os.execvp(command[0], command)
