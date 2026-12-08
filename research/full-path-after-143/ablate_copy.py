"""Compare public get_owned in separately built libraries; two A controls are the same binary."""
import csv
import os
from pathlib import Path
import subprocess
import sys

def main():
    base, inline, basic, late = (str(Path(s).resolve()) for s in sys.argv[1:5])
    limit = int(sys.argv[5]) if len(sys.argv) > 5 else 10
    arms = {'A': base, 'X': base, 'I': inline, 'U': basic, 'B': late}
    before = "AXIUB"
    orders = [o[i:] + o[:i] for o in (before, before[::-1]) for i in range(len(o))]
    core = min(os.sched_getaffinity(0))
    out = csv.writer(sys.stdout)
    out.writerow('r arm bytes depth alloc keys_s cpu_ns_key block_p99_us faults_key end_pss_kib'.split())
    cases = [(64,8,'default'), (4096,8,'default'), (524288,8,'default'), (524288,8,'hot'),
             (1572864,4,'default'), (1572864,4,'hot'),
             (2097151,4,'default'), (2097152,4,'default'), (2097152,4,'hot'),
             (3250177,2,'default'), (3250177,2,'hot')]
    for r in range(limit):
        for size, width, allocator in cases[::(-1 if r % 2 else 1)]:
            env = os.environ.copy()
            if allocator == 'hot':
                env.update(MALLOC_MMAP_THRESHOLD_=str(32 << 20), MALLOC_TRIM_THRESHOLD_=str(128 << 20))
            for arm in orders[r % len(orders)]:
                raw = subprocess.check_output(['taskset','-c',str(core),arms[arm],str(size),str(width),
                                               '128','owned'], env=env, text=True)
                out.writerow((r, arm, size, width, allocator, *raw.strip().split(',')))
                sys.stdout.flush()

if __name__ == '__main__':
    main()
