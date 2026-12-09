"""Create an isolated baseline from the same frozen sources, replacing only list layout adapters."""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import shutil
import subprocess


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--source',type=Path,default=Path(__file__).resolve().parents[2])
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--packed-ref',default='27db4ccea687ec30e2bd25138c55f557c484c25d')
    a=p.parse_args();source=a.source.resolve();out=a.output.resolve()
    if out.exists():raise SystemExit('output must be a new directory')
    out.mkdir(parents=True)
    for name in ['src','crates','tests','examples','tools','.cargo']:
        if (source/name).exists():shutil.copytree(source/name,out/name,ignore=shutil.ignore_patterns('target','__pycache__','*.pyc','.git'))
    for path in source.iterdir():
        if path.is_file() and path.suffix in ['.toml','.lock','.md','.rs'] or path.is_file() and path.name.startswith('LICENSE'):
            shutil.copy2(path,out/path.name)
    changed=['src/native/list.rs','src/native/sort.rs','crates/nazo-state-server/src/commands/sort.rs']
    for name in changed[:2]:
        data=subprocess.check_output(['git','show',f'{a.packed_ref}:{name}'],cwd=source)
        (out/name).write_bytes(data)
    name=changed[2];s=(out/name).read_text();old='item(out, value.as_deref(), version);';new='item(out, *value, version);'
    if s.count(old)!=1:raise SystemExit('SORT adapter no longer matches the bounded baseline patch')
    (out/name).write_text(s.replace(old,new))
    patch=[];manifest={}
    for name in changed:
        left=(source/name).read_bytes();right=(out/name).read_bytes()
        patch.extend(difflib.unified_diff(left.decode().splitlines(True),right.decode().splitlines(True),fromfile='candidate/'+name,tofile='baseline/'+name))
        manifest[name]={'candidate_sha256':hashlib.sha256(left).hexdigest(),'baseline_sha256':hashlib.sha256(right).hexdigest()}
    (out/'list-baseline.diff').write_text(''.join(patch))
    (out/'list-baseline.json').write_text(json.dumps({'packed_reference':a.packed_ref,'source':str(source),'changed_files':manifest,'rdb':'both versions use the same RDB adapter through their respective Native list operations; no RDB source differs','driver_sha256':hashlib.sha256((source/'tools/redis_compat/list_load.rs').read_bytes()).hexdigest()},indent=2)+'\n')
    print(json.dumps({'baseline':str(out),'changed_files':changed,'diff_lines':len(patch)}))
if __name__=='__main__':main()
