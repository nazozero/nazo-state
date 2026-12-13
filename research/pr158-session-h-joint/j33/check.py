"""Reconcile the measured arms, workload, identities, and alarms after review.py."""
import hashlib
import json
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
root = Path(sys.argv[1])
plan = subprocess.check_output([sys.executable,'-B',here / 'plan.py'])
expected = list(map(json.loads, plan.splitlines()))
assert len(expected) == 432
for tag in ('roll-iqu','roll-pu5'):
    meta = json.loads((here/'raw'/f'{tag}.json').read_bytes())
    receipts = meta['receipts']
    for check in ('guard.rc','build.rc','built-anchor','built-local','linked','rc','timed','checked'):
        assert receipts['../'+check] == 0
    assert receipts['local.tree']['lines'] == ['local ad08cee719f5b43a877e66db6b7111cb8e0f1fe5 288b569737445fdf697870a2c7f6d49bfc8633cf a11a71c3ba44b6b0da5b1b14b336c277360ac038']
    assert receipts['anchor.tree']['lines'] == ['anchor 75e65c80a9044fedb91ba505484113e3cbda616c a932cbdc066609414c5e3116e7e3748e481665fc a11a71c3ba44b6b0da5b1b14b336c277360ac038']
    links = dict(line.split('  ',1)[::-1] for line in receipts['links.txt']['lines'])
    assert hashlib.sha256(plan).hexdigest()==links['out/plan.txt']
    for filename,digest in links.items():
        if '/' not in filename and (here / filename).is_file():
            assert hashlib.sha256((here/filename).read_bytes()).hexdigest()==digest,filename
    for path in ('bin/{}/embedded-native','tcp/bin/{}','bin/levels-{}','bin/w8-{}'):
        assert links[path.format('anchor')]==links[path.format('self')]
        assert links[path.format('local')]!=links[path.format('anchor')]
    def rows(name,n):
        data = (root/'original'/tag/f'{name}.jsonl').read_bytes()
        out = list(map(json.loads,data.splitlines()))
        assert len(out) == n
        return out
    assert {a['arm'] for a in rows('capacity',2)} == {'local','anchor'}
    for a in rows('capacity',2):
        assert a['oom_rejected'] and a['transitions']==34 and a['initial'][:2]==a['final'][:2]==[0,0]
    for a in rows('oracle',2):
        assert a['watch_aborted'] and a['final_keys']==a['final_payload']==0
    rows('smoke',8)
    rows('watch',180)
    for index,(actual,expect) in enumerate(zip(rows('short',432),expected,strict=True)):
        assert actual['index']==index and actual['complete']
        assert (actual['arm'],actual['r'])==(expect['arm'],expect['r'])
        assert all(actual[k]==v for k,v in expect['cell'].items())
        assert actual['work']==16*actual['batches']*actual['n']
    for a in rows('service',234):
        assert a['arm'] in ('anchor','self','local','base')
        assert a['work']>0 and a['work']%(a['n']*a['p'])==0
    print(tag, 'launch identities, 432 native cells, 234 service cells, 180 observer windows and correctness checks verified')
