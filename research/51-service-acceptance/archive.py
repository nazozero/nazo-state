"""Persist a small, named, SHA-256 verified research receipt directly from GitHub Actions."""
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parent
REPO = "nazozero/nazo-state"
def gh(url):
    return subprocess.check_output(['gh','api',url])
def sha(b):
    return hashlib.sha256(b).hexdigest()

for job in json.loads((ROOT/'archive-input.json').read_text()):
    name=job['destination']
    if name not in ('host-resource','host-matched','host-trace','host-hour','host-lifecycle'):
        raise ValueError(f'Unknown receipt directory {name}')
    api=f"repos/{REPO}/actions/artifacts/{job['artifact']}"
    identity=json.loads(gh(api))
    if identity['workflow_run']['id']!=job['run'] or identity['digest']!='sha256:'+job['sha256']:
        raise ValueError('artifact identity mismatch')
    payload=gh(api+'/zip')
    if sha(payload)!=job['sha256']:
        raise ValueError('artifact download digest mismatch')
    files={}
    dest=ROOT/'results'/name
    dest.mkdir(parents=True,exist_ok=True)
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        for member in z.infolist():
            if member.is_dir(): continue
            rel=PurePosixPath(member.filename)
            if rel.is_absolute() or '..' in rel.parts or member.file_size>4000000:
                raise ValueError('unexpected receipt member')
            if rel.suffix not in ('.json','.jsonl','.txt','.sha256','.log','.err'):
                continue
            data=z.read(member)
            data.decode('utf-8')
            target=dest/str(rel)
            target.parent.mkdir(parents=True,exist_ok=True)
            if target.exists() and target.read_bytes()!=data:
                raise ValueError(f'refusing to overwrite different evidence: {target}')
            target.write_bytes(data)
            files[str(rel)]=sha(data)
    receipt={**job,'measurement_commit':identity['workflow_run']['head_sha'],'files':files}
    (dest/'ARCHIVE-RECEIPT.json').write_text(json.dumps(receipt,indent=2,sort_keys=True)+'\n')
    print(name,len(files),job['sha256'])
