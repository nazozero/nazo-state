"""Paired production consumers. The allocation build is run outside timing."""
import itertools
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

root = Path(sys.argv[1]).resolve()
cpu = str(min(os.sched_getaffinity(0)))
cases = [
    ('write', 8, 'fixed', 16384), ('write', 32, 'fixed', 16384),
    ('write', 8, 'owned', 16384), ('write', 32, 'owned', 16384),
    ('sync', 8, 'fixed', 256), ('sync', 32, 'fixed', 256),
]
with (root / 'typed.jsonl').open('w', buffering=1) as out:
    for run, order in enumerate(itertools.permutations(('A', 'AA', 'B'))):
        for j in range(len(cases)):
            mode, key_size, value, n = cases[(j + run) % len(cases)]
            for arm in order:
                source = 'A' if arm == 'AA' else arm
                for metric in (('alloc', 'time') if run == 0 else ('time',)):
                    with tempfile.TemporaryDirectory(dir=root) as state:
                        line = subprocess.check_output([
                            'taskset', '-c', cpu, str(root / source / metric),
                            mode, state, str(n), str(key_size), value,
                        ], text=True)
                    elapsed, *counts = map(int, line.split())
                    row = dict(round=run, arm=arm, mode=mode, key_size=key_size,
                               value=value, operations=n, metric=metric, elapsed=elapsed,
                               verified_reopen=True)
                    if counts:
                        row.update(zip(('alloc_calls', 'requested_bytes', 'eight_byte_calls'),
                                       counts, strict=True))
                    print(json.dumps(row), file=out)
