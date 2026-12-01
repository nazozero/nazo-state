from pathlib import Path
from statistics import median
import contextlib,fcntl,hashlib,json,math,os,random,socket,subprocess,sys,time

D=Path(__file__).resolve().parent
sys.path.insert(0,'/workspace/nazo-interface-study-20261201')
from panel import geometry, server, LOCK, throttle
site=int(sys.argv[1]);stage=sys.argv[2]
cores,aux=geometry(site)
binary=D/'target/release/bench74'
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
elf=sha(binary)
base=D/'runs-v2'
location='overlay'
if site==1 and stage!='smoke':
    target=subprocess.check_output(['docker','volume','inspect','nazo-persist-causal-20261201','--format','{{.Mountpoint}}'],text=True).strip()
    root=Path(target).resolve()
    base=(root/'causal74'/'runs-v2').resolve()
    assert base.is_relative_to(root)
    location='xfs'
base.mkdir(exist_ok=True,parents=True)
mount=subprocess.check_output(['findmnt','-T',str(base),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
all_engines=['af3','shadow','kevy','redis','valkey']
network={'redis','valkey'}
def files(p):
    f=[x.stat() for x in p.rglob('*') if x.is_file() and x.name not in ('server.log',)]
    return {'size_bytes':sum(x.st_size for x in f),'allocated_bytes':sum(x.st_blocks*512 for x in f),'files':len(f)}
def req(addr,*tokens):
    host,port=addr.rsplit(':',1)
    with socket.create_connection((host,int(port)),timeout=4) as sock:
        b=[v.encode() for v in tokens]
        sock.sendall(f'*{len(b)}\r\n'.encode()+b''.join(b'$'+str(len(v)).encode()+b'\r\n'+v+b'\r\n' for v in b))
        with sock.makefile('rb') as stream:
            l=stream.readline()
            if l.startswith(b'$'):
                n=int(l[1:]);out=stream.read(n);assert len(out)==n and stream.read(2)==b'\r\n'
                return out
            assert l.startswith(b'+'),l
            return l[1:-2]
def proc_cpu(p):
    s=Path(f'/proc/{p}/stat').read_text().rsplit(')',1)[1].split()
    return sum(int(s[i]) for i in (11,12,13,14))
def pss(p):
    try:
        m={l.split(':',1)[0]:l.split(':',1)[1].strip().split()[0] for l in Path(f'/proc/{p}/smaps_rollup').read_text().splitlines()[1:] if ':' in l}
        return int(m.get('Pss',0))
    except (OSError,IndexError,ValueError):return 0
def compact_net(addr,pid):
    assert b'aof_rewrite_in_progress:0' in req(addr,'INFO','persistence')
    t=time.monotonic_ns();c0=proc_cpu(pid)
    assert b'Background' in req(addr,'BGREWRITEAOF')
    deadline=time.monotonic()+30
    mem=[]
    while True:
        s=req(addr,'INFO','persistence')
        if b'aof_rewrite_in_progress:0' in s and b'aof_rewrite_scheduled:0' in s:
            assert b'aof_last_bgrewrite_status:ok' in s,s[-500:]
            break
        if time.monotonic()>deadline:raise TimeoutError('AOF rewrite')
        ch=Path(f'/proc/{pid}/task/{pid}/children').read_text().split()
        mem.append(pss(pid)+sum(pss(k) for k in ch))
        time.sleep(.01)
    return {'checkpoint_ns':time.monotonic_ns()-t,'checkpoint_cpu_ns':int((proc_cpu(pid)-c0)*1e9/os.sysconf('SC_CLK_TCK')),
            'server_child_sampled_pss_kib':max(mem+[pss(pid)]),'completion_poll_ms':10}

def hist(x,n):
    assert x['samples']==n
    b=x['bins'];assert n==sum(z[1] for z in b)
    for label,q in [('p95_ns',.95),('p99_ns',.99),('p999_ns',.999)]:
        if n==0 or label=='p999_ns' and n<100000:
            assert x[label] is None
            continue
        counted=0
        for val,num in b:
            counted+=num
            if counted>=math.ceil(n*q):
                assert val==x[label],(label,val,x[label],n)
                break
def run_one(eng,n,t,size,keys,rep,sample,prime,keep):
    local=base/f'{stage}-{eng}-{rep}-{t}-{size}'
    local.mkdir(exist_ok=False)
    archive=D/'raw-v2'/local.name;archive.mkdir(parents=True)
    lock=open(LOCK,'a');fancy=eng in network
    with lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        prior=throttle()
        def invoke(mode,addr,pid,versions=None):
            args=[str(binary),mode,eng,str(local),str(keys),str(size),str(t),str(n),str(sample),addr,str(pid),str(prime),
                  str(0xd7400+rep),','.join(map(str,cores)),str(aux)]
            if versions is not None:args.append(json.dumps(versions,separators=(',',':')))
            p=subprocess.run(args,capture_output=True,text=True,timeout=300)
            (archive/f'{mode}.json').write_text(p.stdout)
            (archive/f'{mode}.stderr').write_text(p.stderr)
            if p.returncode:raise RuntimeError((eng,stage,mode,p.stderr[-2800:]))
            return json.loads(p.stdout)
        with server(eng,local,aux,'always') as (addr,pid,cold):
            z=invoke('run',addr,pid)
            grown=files(local)
        assert z['errors']==0 and z['verified_keys']==keys
        hist(z['write']['hist'],n//sample if sample else 0)
        hist(z['read_plain']['hist'],0)
        hist(z['read']['hist'],131072)
        for k in ('write','read_plain','read'):
            del z[k]['hist']['bins']
        versions=z.pop('versions')
        with server(eng,local,aux,'always') as (addr,pid,restart):
            reopened=invoke('read',addr,pid,versions)
            assert reopened['verified_keys']==keys
            if keep:maint=compact_net(addr,pid) if fancy else invoke('checkpoint',addr,pid,versions)
            else:maint={}
            compacted=files(local)
        if keep:
            with server(eng,local,aux,'always') as (addr,pid,post_maint_restart):
                v=invoke('cleanup',addr,pid,versions)
                assert v['verified_absent']==keys
                deleted=files(local)
            with server(eng,local,aux,'always') as (addr,pid,empty_restart):
                v2=invoke('empty',addr,pid)
                assert v2['verified_absent']==keys
            deletion={'phases':v,'size_after_delete':deleted,'empty_open_ns':v2['open_ns'],'restart_empty_ns':empty_restart}
        else:deletion={}
        th=throttle()-prior
    row=z|{'site':site,'mount':mount,'location':location,'rep':rep,'family':stage,'elf':elf,'raw_sha256':sha(archive/'run.json'),
           'throttled':th,'server_ready_ns':cold,'server_restart_ns':restart,'reopen':reopened,'maintenance':maint,
           'before_checkpoint':grown,'after_checkpoint':compacted,'deletion':deletion}
    out.write(json.dumps(row,separators=(',',':'))+'\n');out.flush()
    print('OK',site,stage,eng,t,size,rep,round(n*1e9/row['write']['wall_ns']),row['write']['hist']['p999_ns'],flush=True)
with (D/f'{stage}.jsonl').open('x') as out:
    if stage=='smoke':
        for e in all_engines:run_one(e,128,4,64,16,0,1,0,True)
    elif stage=='paired':
        for rep in range(3):
            for t,sz,n,keys in ((4,4096,3072,256),(1,64,1024,128)):
                order=random.Random(0x7430+rep).sample(all_engines,len(all_engines))
                for arm in order:run_one(arm,n,t,sz,keys,rep,0,3,True)
        if site==2:
            for rep in range(3):run_one('af3bytes',3072,4,4096,256,rep,0,3,True)
    elif stage=='tails':
        order=['shadow','af3','kevy','redis','valkey'] if site==1 else ['af3','shadow']
        for arm in order:run_one(arm,100000,4,4096,256,4,1,3,True)
    else:raise ValueError(stage)
print('BENCH_DONE',site,stage,flush=True)

