"""Diagnostic x86_64 Linux CPU samples, no timed throughput claims."""
import collections as cl,sys,subprocess as sp,os,json,struct,tempfile,ctypes
from pathlib import Path
attr=ctypes.create_string_buffer(struct.pack("IIQQQQQ",0,64,0,0,0,0,96),64)
libc=ctypes.CDLL(None,use_errno=True)
fd=libc.syscall(298,ctypes.byref(attr),0,-1,-1,0)
print('perf_event_open(cycles)',fd,ctypes.get_errno(),file=sys.stderr)
if fd>=0:os.close(fd)
op=os.getenv('H_OP','set')
iters=int(os.getenv('H_ITER','150000'))
for spec in sys.argv[1:]:
    arm,layer=spec.split(':')
    binary=Path('bin')/arm
    with tempfile.TemporaryFile() as f:
        fd=f.fileno()
        c=sp.Popen([binary,layer,op,'1','64','256',str(iters)],pass_fds=[fd],
          env=dict(os.environ,LD_PRELOAD=str(Path('libsample.so').resolve()),H_PROFILE_FD=str(fd)),
          stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{int(os.getenv('H_CORE',32))}))
        assert c.stdout.readline().strip()=='pin'
        c.stdin.write('start\n'); c.stdin.flush()
        assert c.stdout.readline().strip()=='ready'
        lines=[l for l in Path(f'/proc/{c.pid}/maps').read_text().splitlines() if l.endswith('/bin/'+arm)]
        base=int(lines[0].split('-')[0],16)
        end=max(int(l.split()[0].split('-')[1],16) for l in lines)
        f.truncate(0); f.seek(0)
        c.stdin.write('go\n');c.stdin.flush()
        elapsed=int(c.stdout.readline())
        c.communicate('end\n',timeout=15)
        assert c.returncode==0
        f.seek(0)
        pcs=cl.Counter(x-base for x, in struct.iter_unpack('Q',f.read()))
    addrs=[x for x in pcs if 0<=x<end-base]
    syms=sp.check_output(['llvm-symbolizer','--obj='+str(binary),'--output-style=JSON'],input=''.join(hex(a)+'\n' for a in addrs),text=True).splitlines()
    assert len(syms)==len(addrs)
    groups,funcs=cl.Counter(),cl.Counter()
    for a,s in zip(addrs,syms):
        symbols=json.loads(s)['Symbol']
        row=next((f for f in symbols if '/src/byte_memory/' in f['FileName'] or '/src/native/' in f['FileName']),symbols[0])
        file=row['FileName'].split('/src/')[-1].split('/emb/')[-1]
        groups[file+':'+str(row['Line'])]+=pcs[a]
        funcs[row['FunctionName'].split('::h')[0][:136]]+=pcs[a]
    print(json.dumps(dict(arm=arm,layer=layer,op=op,work=iters*256,samples=pcs.total(),elf=groups.total(),
      top_sites=groups.most_common(20),functions=funcs.most_common(12),
      ip=[(hex(a),pcs[a]) for a in sorted(addrs,key=pcs.get,reverse=True)[:8]])),flush=True)
