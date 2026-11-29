#!/usr/bin/env python3
"""Verify retained evidence without rerunning nondeterministic experiments."""
import collections
import csv
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess

ROOT=Path(__file__).resolve().parents[1]
REPO=ROOT.parents[1]
RESULTS=ROOT/'results'
PARENT='35379f847c97405391c0cd38ada2b287a19476a8'
MEASURED='e7817ec3de33b4545d87cc2f4b64adbbe0f83722'

def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def load(name):return json.loads((RESULTS/name).read_text())
def table(name):
    with (RESULTS/name).open(newline='') as file:return list(csv.DictReader(file))

def check_summary(raw,summary,keys):
    groups=collections.defaultdict(list)
    for row in raw:
        assert row['pin_ok']=='True'
        for key,value in row.items():
            if key not in {'name','track','pin_ok'}:assert math.isfinite(float(value))
        groups[tuple(row[k] for k in keys)].append(row)
    assert all(len(values)==3 for values in groups.values())
    checked=0
    for row in summary:
        values=groups[tuple(row[k] for k in keys)]
        for column,value in row.items():
            for suffix,operation in [('_median',statistics.median),('_min',min),('_max',max)]:
                if column.endswith(suffix):
                    metric=column[:-len(suffix)]
                    expected=operation(float(item[metric]) for item in values)
                    assert math.isclose(float(value),expected,rel_tol=1e-9,abs_tol=1e-9),(row,column)
                    checked+=1
    assert len(groups)==len(summary)
    return checked

def main():
    verification=load('verification.json')
    assert verification['complete'] and all(r['returncode']==0 for r in verification['commands'])
    for path,digest in verification['sources'].items():assert sha(REPO/path)==digest,path
    campaign=load('campaign-receipt.json')
    assert campaign['complete'] and campaign['source_commit']==MEASURED
    assert all(r['status']==0 for r in campaign['runs'])
    for path,digest in campaign['sources'].items():assert sha(REPO/path)==digest,path
    assert sha(RESULTS/'runs.csv')==campaign['runs_sha256']
    assert sha(RESULTS/'summary.csv')==campaign['summary_sha256']
    raw=table('runs.csv');summary=table('summary.csv')
    assert len(raw)==777 and len(summary)==259
    cells=check_summary(raw,summary,['name','track','size','readers'])
    follow=load('line-followup-receipt.json')
    assert follow['complete'] and follow['all_pins_pass']
    assert follow['binary_sha256']==campaign['binary_sha256']
    assert sha(RESULTS/'line-followup-runs.csv')==follow['raw_sha256']
    assert sha(RESULTS/'line-followup-summary.csv')==follow['summary_sha256']
    fr=table('line-followup-runs.csv');fs=table('line-followup-summary.csv')
    assert len(fr)==48 and len(fs)==16
    cells+=check_summary(fr,fs,['name','track'])
    assembly=load('benchmark-assembly-audit.json')
    assert assembly['binary_sha256']==campaign['binary_sha256']
    binary=ROOT/'prototype/target/release/hardware-local-seal'
    if binary.exists():assert sha(binary)==campaign['binary_sha256']
    adversarial=load('adversarial.json')
    assert adversarial['complete'] and len(adversarial['cases'])==4
    assert all(case['returncode']==0 for case in adversarial['cases'])
    changed=subprocess.check_output(['git','diff',PARENT,'--name-only'],cwd=REPO,text=True).splitlines()
    assert all(path.startswith('research/hardware-local-seal/') for path in changed),changed
    unchanged=subprocess.check_output(['git','diff',MEASURED,'--name-only','--',str(ROOT/'prototype')],cwd=REPO,text=True)
    assert not unchanged,unchanged
    missing=[]
    for doc in [ROOT/'README.md',ROOT/'REPORT.zh_CN.md']:
        for target in re.findall(r'\]\(([^)]+)\)',doc.read_text()):
            if '://' in target or target.startswith('#'):continue
            path=doc.parent/target.split('#')[0]
            if not path.exists() and path!=RESULTS/'final-audit.json':missing.append(str(path))
    assert not missing,missing
    evidence_files=sorted(p for p in RESULTS.iterdir() if p.is_file() and p.name!='final-audit.json')
    out={'complete':True,'measured_source':MEASURED,'parent':PARENT,
        'source_hashes_checked':len(verification['sources'])+len(campaign['sources']),
        'raw_numeric_rows_checked':len(raw)+len(fr),'summary_rows_checked':len(summary)+len(fs),
        'summary_numeric_cells_recomputed':cells,'all_affinity_markers_true':True,
        'all_algorithm_sources_unchanged_since_measurement':True,'all_parent_files_unchanged':True,
        'binary_sha256':campaign['binary_sha256'],'adversarial_cases':4,
        'report_links_checked':True,'main_merge':False,
        'csv_transport_note':'C4 text upload normalized CRLF to LF in two CSV files. The final checkpoint restores exact original CSV bytes, matching original receipt hashes. No numeric values were changed. Final Git tree equality is verified before moving the remote branch.',
        'evidence_bytes_excluding_this_receipt':sum(p.stat().st_size for p in evidence_files),
        'evidence_files':{p.name:{'bytes':p.stat().st_size,'sha256':sha(p)} for p in evidence_files},
        'review_files':{str(p.relative_to(ROOT)):sha(p) for p in sorted((ROOT/'sources').glob('*.md'))},
        'report_sha256':sha(ROOT/'REPORT.zh_CN.md')}
    (RESULTS/'final-audit.json').write_text(json.dumps(out,indent=2)+'\n')
    print(json.dumps({k:v for k,v in out.items() if k not in {'evidence_files','review_files'}}))

if __name__=='__main__':main()
