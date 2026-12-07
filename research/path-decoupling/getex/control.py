"""Long continuous windows, with two runs of exactly the same baseline ELF."""
import argparse
import csv
import hashlib
import itertools
import os
from pathlib import Path
import random
from bench import run


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    for name in ('baseline', 'candidate', 'disk', 'output'):
        p.add_argument(name)
    p.add_argument('--server-cpu', type=int, default=0)
    p.add_argument('--client-cpu', type=int, default=1)
    args = p.parse_args()
    os.sched_setaffinity(0, {args.client_cpu})
    bins = {'baseline': args.baseline, 'baseline_again': args.baseline, 'candidate': args.candidate}
    digests = {b:hashlib.sha256(Path(b).read_bytes()).hexdigest() for b in bins.values()}
    # Every arm occurs first/middle/last twice in every case.
    permutations = list(itertools.permutations(bins))
    cases = [(mode, op, size) for mode in ('write', 'sync') for op, size in [('GETEX',32), ('GETEX',262144), ('GET',262144)]]
    with open(args.output, 'w') as out:
        writer = None
        for repeat in range(6):
            order = cases.copy()
            random.Random(310 + repeat).shuffle(order)
            for case in order:
                mode, op, size = case
                for position, tag in enumerate(permutations[(repeat + cases.index(case)) % 6]):
                    n = 512 if size > 32 else (32768 if mode == 'write' else 2048)
                    binary = bins[tag]
                    result = run(binary, mode, args.disk, args.server_cpu, op, size, n, 2 if mode == 'sync' else 8, 1)
                    row = dict(round=repeat+1, mode=mode, op=op, size=size, position=position+1, variant=tag, elf_sha256=digests[binary], **result)
                    if writer is None:
                        writer = csv.DictWriter(out, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    out.flush()
