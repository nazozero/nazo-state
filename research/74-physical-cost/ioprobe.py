from pathlib import Path
import hashlib,fcntl,json,os,subprocess,sys
D=Path(__file__).resolve().parent
root=D/'probes';root.mkdir(exist_ok=False)
elf=D/'target/release/bench74'
def sha(p):return hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
N=2048
with (D/'probe.jsonl').open('x') as out,open('/tmp/nazo-state-round5-timing.lock','a') as lk:
    for rep in range(2):
        for e in (('shadow','af3','kevy') if rep==0 else ('kevy','af3','shadow')):
            path=root/f'{e}-{rep}';path.mkdir()
            fcntl.flock(lk,fcntl.LOCK_EX)
            p=subprocess.run([str(elf),'run',e,str(path),'256','4096','4',str(N),'0','-','0','3',str(7400+rep),'254,256,258,260','253'],
                 env=os.environ|{'LD_PRELOAD':str(D/'ioprobe.so')},text=True,capture_output=True,timeout=45,check=True)
            fcntl.flock(lk,fcntl.LOCK_UN)
            rows=[r.split()[1:] for r in p.stderr.splitlines() if r.startswith('IO74 ')]
            assert len(rows)==1 and len(rows[0])==7
            values=[int(v) for v in rows[0]]
            r=json.loads(p.stdout)
            assert r['write']['n']==N and r['verified_keys']==256
            row=dict(zip(('write_calls','write_bytes','pwrite_calls','pwrite_bytes','fdatasync','fsync','sum_sync_wall_ns'),values))
            assert row['fdatasync']+row['fsync']>0
            row.update(n=N,engine=e,rep=rep,elf=sha(elf),instrument=sha(D/'ioprobe.so'))
            out.write(json.dumps(row,separators=(',',':'))+'\n');out.flush()
            print('PROBE',e,rep,row,flush=True)
print('PROBE_DONE',flush=True)

