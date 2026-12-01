"""Capture original receipts for started suites whose registered final archive is still unavailable."""
import argparse
import csv
import gzip
import hashlib
import io
import json
import subprocess
import tarfile
import tempfile
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def capture(args):
    status = []
    counts = Counter()
    files = []
    args.output_dir.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        with tarfile.open(base/'partial.tar','w|') as tar:
            def add(name, raw):
                info=tarfile.TarInfo(name)
                info.size=len(raw)
                info.mode=0o644
                tar.addfile(info,io.BytesIO(raw))
                files.append((name, sha(raw)))
            for p in sorted(args.plan_dir.glob('*.json.gz')):
                label=p.name.removesuffix('.json.gz')
                if label=='durable':
                    continue
                raw_plan=gzip.decompress(p.read_bytes())
                plan=json.loads(raw_plan)
                suite=plan['suite']
                index=args.u_indexes/(suite+'-archive.json')
                unarchived=not index.exists()
                started=False
                for row in plan['rows']:
                    ident=row['id']
                    area=Path(row['directory'])
                    prefix=f'{label}/runs/{ident}/'
                    attempt=area/'attempt.json'
                    rec=area/'receipt.json'
                    rec_sha=attempt_sha=''
                    if rec.exists():
                        raw=rec.read_bytes()
                        receipt=json.loads(raw)
                        if receipt['id']!=ident or receipt['row']!=row or receipt['plan_sha256']!=sha(raw_plan):
                            raise ValueError('receipt identity '+ident)
                        kind=receipt['status']
                        rec_sha=sha(raw)
                        attempt_sha=receipt['artifacts']['attempt.json']
                        if unarchived:
                            started=True
                            add(prefix+'receipt.json',raw)
                            for member,digest in sorted(receipt['artifacts'].items()):
                                if Path(member).name!=member: raise ValueError(member)
                                part=(area/member).read_bytes()
                                if sha(part)!=digest: raise ValueError('mismatched archived file '+ident+' '+member)
                                add(prefix+member,part)
                    elif attempt.exists():
                        raw=attempt.read_bytes()
                        kind='started_without_receipt'
                        claim=json.loads(raw)
                        if claim['id']!=ident or claim['plan_sha256']!=sha(raw_plan):
                            raise ValueError('attempt identity '+ident)
                        if unarchived:
                            started=True
                            add(prefix+'attempt.json',raw)
                        attempt_sha=sha(raw)
                    else:
                        kind='unstarted'
                    status.append((label,ident,row['rep'],row['engine'],kind,attempt_sha,rec_sha))
                    counts[kind]+=1
                if started:
                    add(f'{label}/plan.json',raw_plan)
        dest=args.output_dir/'partial-originals.tar.zst'
        subprocess.run(['zstd','-q','-6','-f',str(base/'partial.tar'),'-o',str(dest)],check=True)
        path=args.output_dir/'attempt-inventory.csv'
        with path.open('w') as handle:
            writer=csv.writer(handle,lineterminator='\n')
            writer.writerow(('plan','id','rep','engine','status','attempt_sha256','receipt_sha256'))
            writer.writerows(status)
        meta={'observed_through_utc':datetime.now(timezone.utc).isoformat(), 'processes':dict(counts),
              'inventory_sha256':sha(path.read_bytes()),'archive_bytes':dest.stat().st_size,
              'archive_sha256':sha(dest.read_bytes()),'archive_git_blob':subprocess.check_output(['git','hash-object',dest],text=True).strip(),
              'original_archive_member_count':len(files), 'archive_suites':sorted({n.split('/')[0] for n,_ in files}),
              'scope':'Only unfinished U archives are copied here. A recorded row contains its original receipt and all declared original hashed files. A receipt-less attempt contributes only its attempt.json.'}
        print(json.dumps(meta,indent=2))


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--plan-dir',type=Path,required=True)
    p.add_argument('--u-indexes',type=Path,required=True)
    p.add_argument('--output-dir',type=Path,required=True)
    capture(p.parse_args())
