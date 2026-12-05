import pathlib,sys,gzip,tarfile,subprocess
d=pathlib.Path(__file__).resolve().parent
stage=sys.argv[1];out=d/stage
(out/'raw').mkdir(parents=True,exist_ok=True)
for h in ['gb1','bfk']:
 with tarfile.open(d/f'{h}-{stage}.tgz') as a:
  for x in a.getmembers():
   p=out/'raw'/pathlib.Path(x.name).name
   b=a.extractfile(x).read()
   if p.suffix=='.jsonl':p.with_suffix('.jsonl.gz').write_bytes(gzip.compress(b,mtime=0))
   else:p.write_bytes(b)
with (out/'summary.txt').open('w') as f:subprocess.run([sys.executable,str(d/'stats.py'),str(out)],check=True,stdout=f)
