#!/usr/bin/env python3
"""Pair separately compiled engines; report complete individual runs as JSONL."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument('--arm', action='append', required=True, help='NAME=/path/to/binary')
parser.add_argument('--rounds', type=int, default=6)
parser.add_argument('--load', action='append', choices=['hot', 'sparse', 'dispersed'])
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--tmpdir', type=Path, required=True)
parser.add_argument('--timing', choices=['both', 'yes', 'no'], default='both')
args = parser.parse_args()
arms = [(s.split('=', 1)[0], Path(s.split('=', 1)[1]).resolve()) for s in args.arm]
assert len({name for name, _ in arms}) == len(arms)
args.tmpdir.mkdir(parents=True, exist_ok=True)
loads = {
    # shards, resident keys, active key set, bytes/value, writers, seals, updates/writer per seal
    'hot':           (8, 256, 256, 4096, 4, 8, 2048),
    'dispersed':     (8, 4096, 4096, 4096, 4, 8, 2048),
    'sparse':        (8, 4096, 4096, 4096, 4, 16, 8),
}
tags = args.load or ['hot', 'sparse', 'dispersed']
timings = {'both': (False, True), 'yes': (True,), 'no': (False,)}[args.timing]
shas = {n: hashlib.sha256(p.read_bytes()).hexdigest() for n, p in arms}
args.output.parent.mkdir(parents=True, exist_ok=True)
def read_text(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return None
env = {'kernel': platform.platform(), 'affinity': sorted(os.sched_getaffinity(0)),
       'cpu_max': read_text('/sys/fs/cgroup/cpu.max'), 'memory_max': read_text('/sys/fs/cgroup/memory.max'),
       'filesystem': subprocess.check_output(['stat', '-f', '-c', '%T', args.tmpdir], text=True).strip(),
       'disks_visible': shutil.disk_usage(args.tmpdir).total}
# Use exclusive output creation to preserve earlier receipts.
with args.output.open('x', buffering=1) as out:
    for pair, tag, timed in itertools.product(range(args.rounds), tags, timings):
        # Rotate/reverse the arm order between repetitions, paired identical workload seeds.
        order = list(arms)
        shift = (pair + tags.index(tag) + int(timed)) % len(arms)
        order = order[shift:] + order[:shift]
        seed = 91111 + pair * 17
        for order_index, (name, binary) in enumerate(order):
            with tempfile.TemporaryDirectory(dir=args.tmpdir) as temp:
                cmd = [str(binary), str(Path(temp) / 'db'), *map(str, loads[tag]), str(seed), str(timed).lower()]
                started = time.time_ns()
                run = subprocess.run(cmd, text=True, capture_output=True)
                record = dict(started_ns=started, pair=pair, order=order_index, arm=name, workload=tag,
                              args=cmd[2:], sha256=shas[name], environment=env, returncode=run.returncode)
                if run.returncode:
                    record.update(stderr=run.stderr, stdout=run.stdout)
                else:
                    record['metrics'] = {k: int(v) for k, v in (s.split('\t') for s in run.stdout.splitlines())}
                out.write(json.dumps(record, separators=(',', ':')) + '\n')
                if run.returncode:
                    raise RuntimeError(run.stderr)
