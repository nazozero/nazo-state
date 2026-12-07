"""Reproduce a matched pair of timing and allocation panels on Linux."""
import argparse
import csv
import hashlib
import itertools
import json
from pathlib import Path
import random
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / 'persistence'))
from compile_bench import build


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('before', type=Path)
    parser.add_argument('trial', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--cpu', required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    libs = {k: getattr(args, k).resolve() for k in ('before', 'trial')}
    cells = list(itertools.product(('3', '8', '64'), ('1', '256'), ('fixed', 'ttl', 'keep', 'resize')))
    for source in ('bench', 'alloc'):
        src = HERE / (source + '.rs')
        binaries = {arm: output / (source + '-' + arm) for arm in libs}
        for arm, lib in libs.items():
            build(src, binaries[arm], lib, False)
        identity = {'source_sha256': digest(src), 'rlib': {k: digest(v) for k,v in libs.items()},
                    'binaries': {k: digest(v) for k,v in binaries.items()}, 'cpu': args.cpu}
        (output / (source + '.json')).write_text(json.dumps(identity, indent=2) + '\n')
        with (output / (source + '.csv')).open('w', newline='') as f:
            writer = csv.writer(f)
            if source == 'alloc':
                writer.writerow(('keys', 'shards', 'scenario', 'arm', 'allocations', 'requested_bytes', 'peak_live_delta', 'ending_live_delta'))
                for n, shards, op in cells:
                    for arm, binary in binaries.items():
                        row = subprocess.check_output([binary, n, shards, op], text=True).strip().split(',')
                        writer.writerow([n, shards, op, arm, *row])
            else:
                writer.writerow(('round', 'order', 'arm', 'keys', 'shards', 'scenario', 'count', 'wall_ns', 'cpu_ns', 'samples', 'p95_ns', 'p99_ns'))
                shuffled = cells.copy()
                rng = random.Random(73)
                for rnd in range(6):
                    rng.shuffle(shuffled)
                    arms = ('before', 'trial') if rnd % 2 == 0 else ('trial', 'before')
                    for n, shards, op in shuffled:
                        for position, arm in enumerate(arms, 1):
                            row = subprocess.check_output(['taskset', '-c', args.cpu, binaries[arm], n, shards, op], text=True).strip().split(',')
                            writer.writerow([rnd + 1, position, arm, n, shards, op, *row])
                            f.flush()


if __name__ == '__main__':
    main()
