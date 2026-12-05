import os,subprocess,sys,shutil,hashlib,tarfile
from pathlib import Path
stage=Path.cwd();host=sys.argv[1];inputs=['base-server','new-server','abi','meter','hot','paced']
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
for block in range(4):
 dst=stage/('block'+str(block));dst.mkdir()
 for p in stage.glob('*.py'):
  s=p.read_text()
  if block%2:
   if p.name in ('panel.py','panel_confirm.py'):assert s.count('(r+j+idx)%2')==2;s=s.replace('(r+j+idx)%2','(r+j+idx+1)%2')
   if p.name=='footprint.py':assert '(r+idx+width)%2' in s;s=s.replace('(r+idx+width)%2','(r+idx+width+1)%2')
   if p.name=='hot268.py':assert 'if idx==0' in s;s=s.replace('if idx==0','if idx==1')
   if p.name=='offer268.py':s=s.replace('if (r+j+idx)%2==0','if (r+j+idx+1)%2==0')
  (dst/p.name).write_text(s)
 for n in inputs:os.link(stage/n,dst/n)
 reference=stage.parent/'tenth'
 assert sha(stage/'abi') == sha(reference/'abi') == '45774879b0ec24a94804778b40032284f65e8c36c08ca796f7f7fd4d6ef7a1f9'
 for suffix in ('-embedded.jsonl','-embedded-confirm.jsonl'):
  original=reference/('block'+str(block))/(host+suffix)
  shutil.copyfile(original,dst/(host+suffix))
  assert sha(original)==sha(dst/(host+suffix))
 subprocess.run(['sh',str(stage.parent/'service-panel.sh'),host],cwd=dst,check=True)
 assert (dst/'done').exists()
with tarfile.open(stage/(host+'-blocks.tgz'),'w:gz') as t:
 for block in range(4):
  dst=stage/('block'+str(block))
  for pat in (host+'-*.jsonl',host+'-env.txt',host+'-elf.sha'):
   for p in dst.glob(pat):t.add(p,arcname='block'+str(block)+'/'+p.name)
(stage/'done').touch()

