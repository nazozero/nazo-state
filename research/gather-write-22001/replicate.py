#!/usr/bin/env python3
"""Decision-changing replication of C's unstable Memory/maintenance controls.

Run on B after its Write panel, same two ELFs. Keep C's adverse rows unchanged.
Six AB/BA pairs for original and longer fixed maintenance work; Memory retains
the original 1M operations. This is a qualification control, not sample replacement.
"""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time

root = Path('/root/gather-measure')
cases = [('memory', 64, 1048576, 1, False), ('memory', 4096, 1048576, 1, False),
         ('write', 4096, 4096, 4, True), ('write', 4096, 65536, 4, True)]
with (root/'replicate.jsonl').open('w') as out:
    for case, (mode,size,ops,cycles,maintenance) in enumerate(cases):
        for r in range(6):
            for variant in (['baseline','candidate'] if (r+case)%2==0 else ['candidate','baseline']):
                with tempfile.TemporaryDirectory(prefix='gather-replicate-') as tmp:
                    binary=root/variant
                    args=['taskset','-c','206,207,208,209',str(binary),mode,'mixed20','throughput',
                        '4',str(size),str(ops),str(37001+r),str(cycles),
                        'yes' if maintenance else 'no',str(Path(tmp)/'state')]
                    start=time.time()
                    p=subprocess.run(args,capture_output=True,text=True,timeout=180)
                    assert p.returncode==0,(p.stdout,p.stderr)
                    row=json.loads(p.stdout)
                    row.update(variant=variant,round=r,case=case,argv=args,
                        elapsed_process_seconds=time.time()-start,
                        elf_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest())
                    out.write(json.dumps(row)+'\n');out.flush()
                print(case,r,variant,flush=True)
