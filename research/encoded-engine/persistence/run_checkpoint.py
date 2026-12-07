"""python run_checkpoint.py MAIN_RELEASE_RLIB CANDIDATE_RELEASE_RLIB EXT4_TEMP > raw.csv"""
import csv, fcntl, hashlib, shutil, subprocess, sys, tempfile
from pathlib import Path
from compile_bench import build
main,candidate,scratch=map(lambda arg:Path(arg).resolve(),sys.argv[1:4])
here=Path(__file__).resolve().parent
with tempfile.TemporaryDirectory(dir=scratch) as tmp:
 work=Path(tmp)
 for label,rlib in [('main',main),('candidate',candidate)]:
    build(here/'checkpoint.rs',work/label,rlib,label=='main')
 out=csv.writer(sys.stdout)
 out.writerow(['round','variant','keys','value_bytes','elapsed_ns','cpu_ns','before_rss_kib','before_pss_kib','high_rss_kib','after_pss_kib','snapshot_file_bytes','binary_sha256','fixture_sha256'])
 for n,width in [(131072,24),(4096,16384)]:
    seed=work/f'seed-{n}'
    subprocess.run([work/'main','seed',seed,str(n),str(width)],check=True)
    with open(seed/'state.wal','rb') as f:fixture=hashlib.file_digest(f,'sha256').hexdigest()
    for rnd in range(6):
      for label in (['main','candidate'] if rnd%2==0 else ['candidate','main']):
        with open('/tmp/nazo-unified-9218-bench.lock','a') as lock, tempfile.TemporaryDirectory(dir=work) as path:
            fcntl.flock(lock,fcntl.LOCK_EX)
            shutil.copy(seed/'state.wal',Path(path)/'state.wal')
            raw=subprocess.check_output(['taskset','-c','4',work/label,'checkpoint',path,str(n),str(width)],text=True)
            with open(work/label,'rb') as binary:binary_hash=hashlib.file_digest(binary,'sha256').hexdigest()
            out.writerow([rnd,label,n,width,*raw.strip().split(','),binary_hash,fixture]);sys.stdout.flush()
