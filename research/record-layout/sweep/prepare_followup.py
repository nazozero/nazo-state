#!/usr/bin/env python3
"""Correct only the stale gate fixture and add a matched no-reader dense control."""
from pathlib import Path

probe=Path("sweep_probe.rs").read_text()
edits=[
    ('matches!(mode,"dense"|"dense_read") && (mode!="dense_read" || i>=ANCHORS)',
     'matches!(mode,"dense"|"dense_read"|"dense_one") && (mode=="dense" || i>=ANCHORS)'),
    ('            if i==0 {','            if i.is_multiple_of(100) {'),
    ('assert!(db.insert_until(key(i),vec![0;64],future).is_none());',
     'assert!(db.insert_until(key(i),vec![i as u8;64],future).is_none());'),
    ('"sparse","dense","dense_read"].contains','"sparse","dense","dense_read","dense_one"].contains'),
    ('let shards=if watchers {1} else {64};','let shards=if watchers || kind=="dense_one" {1} else {64};'),
    ('"stale"|"dense"|"dense_read" =>','"stale"|"dense"|"dense_read"|"dense_one" =>'),
    ('matches!(kind.as_str(),"dense"|"dense_read") && (!watchers || i>=ANCHORS)',
     'matches!(kind.as_str(),"dense"|"dense_read"|"dense_one") && (kind=="dense" || i>=ANCHORS)'),
]
for a,b in edits:
    assert probe.count(a)==1,(a,probe.count(a))
    probe=probe.replace(a,b)
for arm in ("baseline","tuple"):
    path=Path(arm)/"acceptance"
    (path/"sweep_followup.rs").write_text(probe)
    with (path/"Cargo.toml").open("a") as out:
        out.write('\n[[bin]]\nname = "sweep-followup"\npath = "sweep_followup.rs"\n')

runner=Path("run.py").read_text()
runner=runner.replace('OUT=ROOT/"out"','OUT=ROOT/"followup"').replace('CASES=("none","stale","sparse","dense","dense_read")','CASES=("stale","dense_one")')
runner=runner.replace('"release/sweep-probe"','"release/sweep-followup"').replace("CASES[:-1]","CASES").replace('==114','==48')
runner=runner.replace('"acceptance/sweep_probe.rs"','"acceptance/sweep_followup.rs"')
Path("run_followup.py").write_text(runner)
