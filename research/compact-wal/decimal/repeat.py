"""Python PANEL.py BASE_ELF TRIAL_ELF OUT.csv; run on Linux with >=4 available CPUs.
Read tcp_controls.rs from the frozen #144 directory at 38142bf0.
"""
from pathlib import Path
import csv,itertools,os,socket,statistics,subprocess,sys,tempfile,time
base,cand,out=map(lambda x:Path(x).resolve(),sys.argv[1:])
cps=sorted(os.sched_getaffinity(0));assert len(cps)>=4
servercpus=','.join(map(str,cps[-2:])); clientcpus=','.join(map(str,cps[:-2]))
def change(t,a,b):
    assert t.count(a)==1,a
    return t.replace(a,b)
def frame(*p):
    return b'*%d\r\n'%len(p)+b''.join(b'$%d\r\n'%len(v)+v+b'\r\n' for v in p)
def guard(bin,mode,db):
    cmd=[bin,'127.0.0.1:0','2']
    if mode!='memory':cmd+= [db,mode]
    p=subprocess.Popen(cmd,stdout=subprocess.PIPE)
    try:
        port=int(p.stdout.readline().rsplit(b':',1)[1]); s=socket.create_connection(('127.0.0.1',port));f=s.makefile('rb')
        for val in (b'',b'0',b'-0',b'00',b'-01',b'+7',b'9a',b'99',b'-99',b'100',b'-100',b'1',b'-1',b'100000000000000000',b'-999999999999999999',b'999999999999999999',b'9223372036854775807',b'-9223372036854775808'):
            for cmd,delta in [(b'INCR',1),(b'DECR',-1),(b'INCRBY',-1),(b'DECRBY',1),(b'INCRBY',2)]:
                s.sendall(frame(b'SET',b'h',val,b'PX',b'600000'));assert f.readline()==b'+OK\r\n'
                args=[cmd,b'h']
                if cmd.endswith(b'BY'):args.append(str(delta if cmd==b'INCRBY' else -delta).encode())
                s.sendall(frame(*args));line=f.readline()
                try:n=int(val)
                except ValueError:n=None
                if n is None or str(n).encode()!=val or not -(1<<63)<=n<1<<63:
                    assert line.startswith(b'-ERR'),(val,cmd,line);expected=val
                elif not -(1<<63)<=n+delta<1<<63:
                    assert line.startswith(b'-ERR'),(val,cmd,line);expected=val
                else:
                    expected=str(n+delta).encode();assert line==b':'+expected+b'\r\n',(val,cmd,expected,line)
                s.sendall(frame(b'GET',b'h')+frame(b'PTTL',b'h'))
                assert f.readline()==b'$%d\r\n'%len(expected)
                assert f.read(len(expected)+2)==expected+b'\r\n'
                assert int(f.readline()[1:].strip())>0
        s.sendall(frame(b'DEL',b'h')+frame(b'INCR',b'h'));assert f.readline()==b':1\r\n' and f.readline()==b':1\r\n'
        f.close();s.close()
    finally:p.kill();p.wait()
def main():
    t=Path(__file__).with_name('oldclient.rs').read_text()
    a=t.index('    if !reads {\n        ctl.get_mut()');b=t.index('    let barrier=',a)
    t=t[:a]+r'''    let (initial,down)=match tag {
       "short-up" => (0i64,false), "long-up"=>(12345678901234000i64,false),
       "negative-down"=>(-12345678901234000i64,true), _=>unreachable!()
    };
    let digits=initial.to_string();let mut init=b"*3\r\n$3\r\nSET\r\n$10\r\nshared-hot\r\n".to_vec();
    arg(digits.as_bytes(),&mut init);ctl.get_mut().write_all(&init).unwrap();assert_eq!(line(&mut ctl,&mut reply),b"+OK");
'''+t[b:]
    t=change(t,'let incr=b"*2\\r\\n$4\\r\\nINCR\\r\\n$10\\r\\nshared-hot\\r\\n".repeat(pipeline);',
             r'let incr=if down {b"*2\r\n$4\r\nDECR\r\n$10\r\nshared-hot\r\n"} else {b"*2\r\n$4\r\nINCR\r\n$10\r\nshared-hot\r\n"}.repeat(pipeline);')
    t=change(t,'let n=str::from_utf8(n).unwrap().parse::<u64>().unwrap();','let v=str::from_utf8(n).unwrap().parse::<i64>().unwrap();let n=(if down {initial-v} else {v-initial}) as u64;')
    t=t[:t.index('    run(&a[1],&a[2],"counter",4,2048,0);')]+'''    for tag in ["short-up","long-up","negative-down"] {
      run(&a[1],&a[2],tag,4,4096,0);
    }
    for tag in ["short-up","long-up"] { run(&a[1],&a[2],tag,4,4096,1_250_000); }
}
'''
    with tempfile.TemporaryDirectory() as scratch:
        d=Path(scratch);r=d/'client.rs';r.write_text(t)
        subprocess.run(['rustc','--edition=2024','-O',r,'-o',d/'client'],check=True)
        for label,exe in [('A',base),('B',cand)]:
            for m in ['memory','write','sync-group','write-published']:
                guard(exe,m,d/(label+m))
        arms={'A':base,'X':base,'B':cand}
        with out.open('w',buffering=1) as f:
            w=csv.writer(f);w.writerow('round arm case connections pipeline batches offered rate cpu p99 planned pss reactors'.split())
            for i,order in enumerate(itertools.permutations(arms)):
                for arm in order:
                    p=subprocess.Popen(['taskset','-c',servercpus,arms[arm],'127.0.0.1:0','12'],stdout=subprocess.PIPE)
                    try:
                        port=p.stdout.readline().split(b':')[-1].strip().decode()
                        r=subprocess.check_output(['taskset','-c',clientcpus,d/'client','127.0.0.1:'+port,str(p.pid)],text=True,timeout=50)
                        for line in r.splitlines():
                            vals=line.split(',');assert int(vals[-1])==2,(arm,line)
                            w.writerow([i,arm,*vals])
                    finally:p.kill();p.wait()
    rows=list(csv.DictReader(out.open()))
    for tag,off in sorted(set((x['case'],x['offered']) for x in rows)):
        xs=[x for x in rows if x['case']==tag and x['offered']==off]
        print(tag,off,end=' ')
        for m in ['rate','cpu','p99','planned']:
            ratio=[]
            for i in range(6):
                v={x['arm']:float(x[m]) for x in xs if x['round']==str(i)}
                ratio.append(v['B']/(v['A']*v['X'])**.5)
            print(m,round(statistics.median(ratio),4),end=' ')
        print(flush=True)
if __name__=='__main__':main()
