from pathlib import Path
import fcntl,json,os,subprocess,sys,tempfile
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);root=Path(sys.argv[2]).resolve()
cores,aux={1:("362,364,366,368","361"),2:("254,256,258,260","253")}[site]
with open('/tmp/nazo-state-round5-timing.lock','a') as lock,tempfile.TemporaryDirectory(dir=root,prefix='nazo74-io-') as p, open(D/'ioprobe.jsonl','x') as out:
    fcntl.flock(lock,fcntl.LOCK_EX)
    for i,arm in enumerate(['af3','local1','local4','grow4','local4','grow4','local1','af3']):
        path=Path(p)/str(i)
        args=[str(D/'target/release/bench74'),'run',arm,str(path),'64','4096','4','512','0','','0','3','880',cores,aux]
        r=subprocess.run(args,text=True,capture_output=True,timeout=30,check=True,
            env=os.environ|{'LD_PRELOAD':str(D/'ioprobe.so')})
        s=[x.split()[1:] for x in r.stderr.splitlines() if x.startswith('IO74 ')]
        assert len(s)==1,r.stderr[-900:]
        stats=dict(zip(['write_calls','write_bytes','pwrite_calls','pwrite_bytes','fdatasync','fsync','sum_sync_ns'],map(int,s[0]),strict=True))
        z=json.loads(r.stdout)
        if z['before']:
            d=lambda k:z['after'][k]-z['before'][k]
            assert (stats['fdatasync'],stats['pwrite_bytes'])==(2*d('batches'),d('payload_bytes')+d('witness_bytes')), (stats,z['before'],z['after'])
        stats.update(engine=arm,site=site,n=z['write']['n'],wall_ns=z['write']['wall_ns'])
        out.write(json.dumps(stats)+'\n')
        out.flush()
print('IO_DONE')
