#!/usr/bin/env python3
"""Recompute original TWA/capacity artifacts; never builds or runs a service."""
import argparse,json
from pathlib import Path
import followup_verify as verifier
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--evidence-dir',required=True,type=Path)
args=parser.parse_args()
p=Path(__file__).resolve().parent
for filename,expected in verifier.ARCHIVES.items():
    archive=verifier.Archive(args.evidence_dir/filename,expected)
    before=verifier.CHECKS
    try:
        report=verifier.archive_checks(archive)
        report['verification_checks']=verifier.CHECKS-before
        report['source_v1_wal_profile_confirmed']=all(row['wal_bound_profile']=='source-v1' for cell in report['cells'] for row in cell['observations'])
        (p/(Path(filename).stem+'.full-review.json')).write_text(json.dumps(report,ensure_ascii=False,indent=2,allow_nan=False)+'\n')
    finally:
        archive.zip.close()
import closeout  # runs bounded source-v1 and summary checks from the verified reports
