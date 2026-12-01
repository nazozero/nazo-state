"""Verify one stock archive index, member digests and the V receipts without extracting files."""
import argparse
import csv
import hashlib
import json
from pathlib import Path, PurePosixPath
import subprocess
import tarfile


def digest(path):
    with path.open('rb') as handle:
        return hashlib.file_digest(handle, 'sha256').hexdigest()


def verify(index, v_hashes, label):
    manifest=json.loads(index.read_bytes())
    expected={}
    for row in csv.DictReader(v_hashes.open()):
        if row['plan']==label:
            expected[row['id']]=row
    seen={}
    archives=[]
    plan_bytes=None
    member_locators=set()
    for item in manifest['archives']:
        name=item['file']
        assert Path(name).name==name
        path=index.parent/name
        assert digest(path)==item['sha256'] and path.stat().st_size==item['bytes']
        members={}
        with subprocess.Popen(['zstd','-dc',str(path)],stdout=subprocess.PIPE) as proc:
            with tarfile.open(fileobj=proc.stdout,mode='r|') as tar:
                for member in tar:
                    parts=PurePosixPath(member.name).parts
                    assert member.isfile() and '..' not in parts and not PurePosixPath(member.name).is_absolute()
                    assert member.name not in member_locators
                    member_locators.add(member.name)
                    raw=tar.extractfile(member)
                    if member.name=='plan.json':
                        plan_bytes=raw.read()
                        dg=hashlib.sha256(plan_bytes).hexdigest()
                    elif len(parts)==3 and parts[0]=='runs' and parts[2]=='receipt.json':
                        data=raw.read()
                        dg=hashlib.sha256(data).hexdigest()
                        receipt=json.loads(data)
                        assert parts[1]==receipt['id'] and receipt['plan_sha256']==manifest['plan_sha256']
                        assert parts[1] not in seen
                        assert name==f"{manifest['suite']}-r{receipt['row']['rep']}.tar.zst"
                        seen[parts[1]]=(dg,receipt)
                    else:
                        dg=hashlib.file_digest(raw,'sha256').hexdigest()
                    members[member.name]=dg
            assert proc.wait()==0
        assert len(members)==item['files']
        for member,dg in members.items():
            parts=PurePosixPath(member).parts
            if len(parts)==3 and parts[0]=='runs' and parts[2]=='receipt.json':
                receipt=seen[parts[1]][1]
                for filename, sha in receipt.get('artifacts',{}).items():
                    assert members['runs/'+parts[1]+'/'+filename]==sha
                if parts[1] in expected:
                    row=expected[parts[1]]
                    assert dg==row['receipt_sha256']
                    assert members['runs/'+parts[1]+'/stdout.jsonl']==row['stdout_sha256']
        archives.append(item)
    assert plan_bytes and hashlib.sha256(plan_bytes).hexdigest()==manifest['plan_sha256']
    plan=json.loads(plan_bytes)
    rows={r['id']:r for r in plan['rows']}
    assert all(receipt['row']==rows[i] for i,(_,receipt) in seen.items())
    assert set(expected).issubset(seen)
    assert set(seen)<=set(rows)
    missed=sorted(set(rows)-set(seen))
    invalid=sorted(i for i,(_,r) in seen.items() if r['status']!='recorded')
    return dict(plan=label,plan_sha256=manifest['plan_sha256'],expected=len(rows),archive_sha256s=archives,
                in_archive=len(seen),matched_independent_receipts=len(expected),missing_ids=missed,
                failed_ids=invalid,archive_index_sha256=digest(index))


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('index',type=Path)
    p.add_argument('v_hashes',type=Path)
    p.add_argument('label')
    args=p.parse_args()
    print(json.dumps(verify(args.index,args.v_hashes,args.label),indent=2))
