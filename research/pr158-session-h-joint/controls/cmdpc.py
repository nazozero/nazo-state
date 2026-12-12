"""Unmodified public embedded argv/frame commands sampled after setup."""
from collections import Counter
import sys,subprocess as sp,os,json,struct,tempfile
from pathlib import Path
def profile(arm,mode,op,n):
    binary=Path('bin/commands-'+arm+'-builtin').resolve()
    with tempfile.TemporaryFile() as f:
        fd=f.fileno()
        env=dict(os.environ,LD_PRELOAD=str(Path('libsample.so').resolve()),H_PROFILE_FD=str(fd),
                 BATCH_LIMIT=str(n),MIN_BATCHES=str(n),KEYS='64',PIPELINE='16',VALUE_BYTES='32')
        if mode=='request':env['COMMAND_API']='request'
        with sp.Popen([binary,'memory','-',op,'0'],pass_fds=[fd],env=env,
                 stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{168})) as c:
            try:
                assert json.loads(c.stdout.readline())==dict(phase='ready')
                lines=[l for l in Path(f'/proc/{c.pid}/maps').read_text().splitlines() if l.endswith(str(binary))]
                base=min(int(l.split('-')[0],16) for l in lines)
                end=max(int(l.split()[0].split('-')[1],16) for l in lines)
                f.truncate(0); f.seek(0)
                c.stdin.write('go\n');c.stdin.flush()
                assert json.loads(c.stdout.readline())==dict(phase='measured')
                size=os.fstat(fd).st_size
                out,err=c.communicate('verify\n',timeout=25)
                assert c.returncode==0,err
                row=json.loads(out)
                assert row['batches']==n and row['final_state_verified'] and not row['debug_assertions']
            finally:
                if c.poll() is None:c.kill()
        f.seek(0)
        pcs=Counter(x-base for x, in struct.iter_unpack('Q',f.read(size)))
    addrs=[x for x in pcs if 0<=x<end-base]
    syms=sp.check_output(['llvm-symbolizer','--obj='+str(binary),'--output-style=JSON'],input=''.join(hex(a)+'\n' for a in addrs),text=True).splitlines()
    assert len(syms)==len(addrs)>0
    sites,funcs,files,leaf=Counter(),Counter(),Counter(),Counter()
    for a,s in zip(addrs,syms):
        frames=json.loads(s)['Symbol']
        r=next((f for f in frames if '/h158/' in f['FileName']),frames[0])
        file=r['FileName'].split('/src/')[-1].split('/emb/')[-1]
        sites[file+':'+str(r['Line'])]+=pcs[a]
        files[file]+=pcs[a]
        funcs[r['FunctionName'].split('::h')[0][:136]]+=pcs[a]
        leaf[frames[0]['FunctionName'][:90]]+=pcs[a]
    print(json.dumps(dict(arm=arm,surface=mode,op=op,work=row['commands'],samples=pcs.total(),elf=sites.total(),
        files=files.most_common(32),sites=sites.most_common(36),functions=funcs.most_common(22),leaf=leaf.most_common(14),
        ip=[(hex(a),pcs[a]) for a in sorted(addrs,key=pcs.get,reverse=True)[:12]])),flush=True)
if __name__=='__main__':
    for arm in sys.argv[1:]:
        for mode in ('commands','request'):
            for op in os.getenv('OPS','get,set').split(','):profile(arm,mode,op,int(os.getenv('N','327680')))
