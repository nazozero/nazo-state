from grid import *
import struct
from statistics import median
with open(host+'-278wire.jsonl','x',buffering=1) as f:
 for r in range(4):
  for arm in (['main','candidate','Kevy'] if r%2==0 else ['Kevy','candidate','main']):
   for cmd in ['GET','SET']:
    progs['Nazo']='try278' if arm=='candidate' else 'measured'
    with tempfile.TemporaryDirectory(dir=p) as td:
     d=Path(td);ctr=d/'counter';ctr.write_bytes(bytes(8192))
     os.environ.update(LD_PRELOAD=str(p/'wire278.so'),WIRE278=str(ctr))
     with serve('Kevy' if arm=='Kevy' else 'Nazo',1,d) as (port,pr,_):
      os.environ.pop('LD_PRELOAD');os.environ.pop('WIRE278')
      z=subprocess.run(['taskset','-c',mask(cli[:1]),str(p/'meter278'),str(port),str(pr.pid),cmd,'64','1','1','4096','4096',str(751291+r%2)],env=os.environ|{'GATE278':str(ctr)},capture_output=True,text=True,check=True)
      a=struct.unpack('<1024Q',ctr.read_bytes());hist=a[20:1020]
      def pct(q):
       u=0
       for i,x in enumerate(hist):
        u+=x
        if u>=sum(hist)*q:return i*50
      add(f,dict(host=host,r=r,cmd=cmd,arm=arm,reads=a[1],rx_bytes=a[2],sends=a[3],tx_bytes=a[4],exec_samples=a[6],exec_mean_ns=a[5]/a[6] if a[6] else None,exec_p50_bin_ns=pct(.5),exec_p99_bin_ns=pct(.99),poll_now=a[7],poll_block=a[8],poll_empty=a[9],verified=z.stdout.split()[1]))
