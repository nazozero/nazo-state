"""Create a lossless corpus with one archive per repetition and content hashes."""
from pathlib import Path
import argparse,hashlib,json,subprocess,tarfile
p=argparse.ArgumentParser(description=__doc__);p.add_argument('suite_root',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
plan=json.loads((a.suite_root/'plan.json').read_text())
suite=plan['suite'];a.out.mkdir(parents=True,exist_ok=True)
rows=plan['rows'];groups={r['rep'] for r in rows}
def dg(f):
    with f.open('rb') as s:return hashlib.file_digest(s,'sha256').hexdigest()
record={'suite':suite,'plan_sha256':dg(a.suite_root/'plan.json'),'archives':[]}
def package(name,paths):
    outfile=a.out/(name+'.tar.zst')
    if outfile.exists():raise FileExistsError(outfile)
    with outfile.open('xb') as out:
        proc=subprocess.Popen(['zstd','-T1','-6','--quiet','-c'],stdin=subprocess.PIPE,stdout=out)
        try:
            with tarfile.open(fileobj=proc.stdin,mode='w|') as tar:
                for rel in sorted(paths): tar.add(a.suite_root/rel,arcname=rel,recursive=False)
        finally: proc.stdin.close()
        if proc.wait()!=0:raise RuntimeError('compression failed')
    subprocess.run(['zstd','--test','--quiet',outfile],check=True)
    record['archives'].append(dict(file=outfile.name,sha256=dg(outfile),bytes=outfile.stat().st_size,files=len(paths)))
for rep in sorted(groups):
    paths=[]
    for r in rows:
        if r['rep']!=rep:continue
        folder=a.suite_root/'runs'/r['id']
        for q in folder.rglob('*'):
            if q.is_file():
                # Successful runs automatically remove transient WAL/AOF; preserve failed output on disk if present.
                paths.append(str(q.relative_to(a.suite_root)))
    if paths:package(f'{suite}-r{rep}',paths)
keep=['plan.json']+(['audit.json'] if (a.suite_root/'audit.json').exists() else [])
package(f'{suite}-audit',keep)
(a.out/f'{suite}-archive.json').write_text(json.dumps(record,indent=2)+'\n')
