"""Diagnostic ELF only. No product path runs with an omitted observation."""
import os
import random
from run import run, panel
from pathlib import Path

rng = random.Random(158003)
masks = dict(normal=0, null=0, nocounters=4, noreport=1, noprobe=2)
for name in masks:
    p = Path('bin') / ('lab' + name)
    if not p.exists():
        p.symlink_to('hcut')
    assert p.samefile('bin/hcut')
for pair in range(3):
    cells = [0, 1, 2, 3, 6]
    orders = {i: rng.sample(list(masks), len(masks)) for i in cells}
    for lane in [0, 1]:
        for i in rng.sample(cells, len(cells)):
            order = orders[i]
            op,p,n,size,blocks = panel[i]
            for key in (order[::-1] if lane else order):
                os.environ['H_TEST_CUT'] = str(masks[key])
                run('lab'+key, (op,p,n,size,(blocks+1)//2), pair*2+lane)
