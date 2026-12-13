#!/usr/bin/env python3
"""A-only integration panel; immutable plan, all windows and failures retained."""
import argparse, contextlib, hashlib, json, os, pathlib, random, signal, subprocess as sp, time

P = pathlib.Path
SEED = 15820261213
EXPECTED = {"main": "6b95449d493b72690265a5ec23ec0c7dcad1bf8e",
            "parent": "e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b",
            "candidate": "f7818ce4bdb453eb0a7aa0576880b8e099680a49",
            "thread_only": "7abb5f7499ace1f050c42f455a6a92843bacb7c7"}
CELLS = ([dict(surface="tcp", op=op, n=16, p=16, size=64, blocks=blocks)
          for op, blocks in [("get",80),("set",80),("mget",50),("mix",100)]] +
         [dict(surface="tcp",op="get",n=4,p=1,size=64,blocks=4),
          dict(surface="tcp",op="get",n=16,p=64,size=4096,blocks=5)] +
         [dict(surface="native",op=op,n=4,size=64,batches=262144)
          for op in ("get","set","mget","mix","varset")] +
         [dict(surface="native",op=op,n=1,size=64,batches=262144) for op in ("get","set")] +
         [dict(surface="commands",op=op,n=4,size=64,batches=32768)
          for op in ("get","set","mget","mix")] +
         [dict(surface="commands",op=op,n=1,size=64,batches=131072) for op in ("get","set")])

def digest(path): return hashlib.sha256(P(path).read_bytes()).hexdigest()
def cpu(pid): return time.clock_gettime_ns((-pid-1)*8+2)
def memory(pid):
    return {s.split(':')[0]:int(s.split()[1]) for s in P(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
            if s.startswith(('Rss:', 'Pss:', 'Pss_Anon:', 'Pss_File:'))}
def steal(cpus):
    names={f'cpu{n}' for n in cpus}
    return sum(int(s.split()[8]) for s in P('/proc/stat').read_text().splitlines() if s.split()[0] in names)
def affinity(cpus): return lambda: os.sched_setaffinity(0,set(cpus))
def timeout(*_): raise TimeoutError('owned window exceeded 55 seconds')
def cleanup(p):
    if p.poll() is None:
        p.terminate()
        try: p.wait(timeout=5)
        except sp.TimeoutExpired: p.kill(); p.wait(timeout=5)

def prepare(root, out, surface, tcp_width):
    assert not os.environ.get('LD_PRELOAD'), 'unexpected process instrumentation'
    cpus=sorted(os.sched_getaffinity(0))
    required = 4 if surface == 'embedded' else 2*tcp_width
    assert len(cpus)>=required, 'panel requires disjoint server/client CPU sets and four embedded CPUs'
    info={}
    for role, sha in EXPECTED.items():
        if surface=='embedded' and role=='thread_only':
            continue
        manifest=json.loads((root/role/'manifest.json').read_text())
        assert manifest['complete'] and manifest['source']['commit']==sha, (role,manifest)
        assert 'rustc 1.100.0 ' in manifest['rustc']
        driver = manifest.get('measurement_driver') or manifest.get('measurement_driver_relink')
        if surface!='tcp':
            assert driver['source_sha256']==digest(P(__file__).with_name('embedded-sampled.rs'))
        binaries={name:item for name,item in manifest['binaries'].items()
                  if surface!='tcp' or name in ('server','tcp-client')}
        for name, item in binaries.items():
            assert digest(root/role/name)==item['sha256'], (role,name)
        info[role]={'manifest_sha256':digest(root/role/'manifest.json'), 'source':manifest['source'], 'binaries':binaries,
                    'measurement_driver':driver}
    # All launches use the parent copy of the load generator, including main.
    rng=random.Random(SEED)
    cells={i:c for i,c in enumerate(CELLS)
           if surface=='all' or (c['surface']=='tcp')==(surface=='tcp')}
    windows=[]
    for r in range(6):
        if r%2==0:
            orders={}
            phase_orders={i:rng.sample(['aa','ab'],2) for i in cells}
            for i,c in cells.items():
                for phase in ('aa','ab'):
                    arms=(['parent','self'] if phase=='aa' else
                          ['parent','candidate'] if c['surface']=='commands' else
                          ['main','parent','thread_only','candidate'] if c['surface']=='tcp' else
                          ['main','parent','candidate'])
                    orders[phase,i]=rng.sample(arms,len(arms))
        for i in rng.sample(list(cells),len(cells)):
            for phase in (phase_orders[i] if r%2==0 else phase_orders[i][::-1]):
                for arm in (orders[phase,i] if r%2==0 else orders[phase,i][::-1]):
                    windows.append({'phase':phase,'round':r,'cell_id':i,'arm':arm,'cell':CELLS[i]})
    plan={'seed':SEED,'rounds':6,'surface_panel':surface,'windows':windows,'builds':info,'server_cpus':cpus[:tcp_width],'client_cpus':cpus[tcp_width:2*tcp_width],
          'embedded_cpus':cpus[:4],'server_maxclients':128,'server_shards':'unmodified default; 256 with >1 available CPU',
          'embedded_shards':256,'latency_units':'ns per full TCP pipeline; embedded samples one complete API operation per 16, rotating the selected position every four batches; no division by 16',
          'selection':'retain all windows; paired median and signs; adverse flag requires >max(5%, absolute AA median offset) with >=5/6 adverse pairs; report all other results too',
          'host':{'uname':list(os.uname()),'affinity':cpus,'meminfo':P('/proc/meminfo').read_text(),
                  'cpuinfo':P('/proc/cpuinfo').read_text()},'controller_sha256':digest(__file__)}
    out.mkdir(parents=True,exist_ok=False)
    (out/'plan.json').write_text(json.dumps(plan,indent=2,sort_keys=True)+'\n')
    return plan

def window(root,out,plan,row,index,scale=1):
    c=row['cell']; arm=row['arm']; role='parent' if arm=='self' else arm
    surface,op,n,size=c['surface'],c['op'],c['n'],c['size']
    processes=[]
    with contextlib.ExitStack() as stack:
        serr=stack.enter_context((out/f'{row["phase"]}-{index:04}-server.log').open('w'))
        cerr=stack.enter_context((out/f'{row["phase"]}-{index:04}-client.log').open('w'))
        try:
            if surface=='tcp':
                server=sp.Popen([str(root/role/'server'),'127.0.0.1:0',str(plan['server_maxclients'])],
                    stdout=sp.PIPE,stderr=serr,text=True,preexec_fn=affinity(plan['server_cpus']))
                processes.append(server)
                address=server.stdout.readline().strip()
                assert address.startswith('127.0.0.1:'),address
                count=c['blocks']*(2560//c['p'])*scale
                work=n*c['p']*count
                client=sp.Popen([str(root/'parent'/'tcp-client'),address,op,str(c['p']),str(n),str(count),str(size)],
                    stdin=sp.PIPE,stdout=sp.PIPE,stderr=cerr,text=True,preexec_fn=affinity(plan['client_cpus']))
                target=server
            else:
                batches=c['batches']*scale
                work=n*16*batches
                env=dict(os.environ,A_CPUS=','.join(map(str,plan['embedded_cpus'])))
                client=sp.Popen([str(root/role/('embedded-native' if surface=='native' else 'embedded-commands')),
                    surface,op,str(n),str(size),str(batches)],stdin=sp.PIPE,stdout=sp.PIPE,stderr=cerr,text=True,
                    env=env,preexec_fn=affinity(plan['embedded_cpus']))
                target=client
            processes.append(client)
            assert client.stdout.readline().strip()=='ready'
            warm=memory(target.pid)
            target_cpus = plan['server_cpus'] if surface=='tcp' else plan['embedded_cpus']
            before_steal=steal(target_cpus)
            client_cpu=cpu(client.pid)
            target_cpu=cpu(target.pid)
            client.stdin.write('go\n');client.stdin.flush()
            ns=int(client.stdout.readline())
            target_cpu=cpu(target.pid)-target_cpu
            client_cpu=cpu(client.pid)-client_cpu
            after=memory(target.pid)
            stolen=steal(target_cpus)-before_steal
            tail=client.communicate('check\n' if surface=='tcp' else 'verify\n',timeout=20)[0]
            assert client.returncode==0
            if surface=='tcp':assert server.poll() is None
            quantiles=list(map(int,tail.split()))
            assert len(quantiles)==(4 if surface=='tcp' else 6),quantiles
            assert 0<quantiles[0]<=quantiles[1]<=quantiles[2]<=quantiles[3]
            return dict(row,index=index,complete=True,role=role,work=work,elapsed_ns=ns,qps=work*1e9/ns,
                cpu_ns=target_cpu,cpu_ns_per_op=target_cpu/work,client_cpu_ns=client_cpu,
                p50_ns=quantiles[0],p95_ns=quantiles[1],p99_ns=quantiles[2],p999_ns=quantiles[3],
                memory_kib=after,warm_memory_kib=warm,steal_ticks=stolen,steal_cpus=target_cpus,
                **({'runqueue_ns':quantiles[4],'timeslices':quantiles[5]} if surface!='tcp' else {}))
        finally:
            for p in reversed(processes):cleanup(p)

def main():
    p=argparse.ArgumentParser()
    p.add_argument('action',choices=['prepare','run','smoke'])
    p.add_argument('--binaries',type=P,required=True)
    p.add_argument('--output',type=P,required=True)
    p.add_argument('--surface',choices=['all','tcp','embedded'],default='all')
    p.add_argument('--tcp-width',type=int,choices=[2,4],default=4)
    args=p.parse_args(); root=args.binaries.resolve(); out=args.output.resolve()
    if args.action=='prepare':
        plan=prepare(root,out,args.surface,args.tcp_width)
        print(json.dumps({'plan_sha256':digest(out/'plan.json'),'windows':len(plan['windows'])}))
        return
    plan=json.loads((out/'plan.json').read_text())
    assert plan['controller_sha256']==digest(__file__),'controller changed after freeze'
    signal.signal(signal.SIGALRM,timeout)
    windows=plan['windows']
    if args.action=='smoke':
        # Independent output, never appended to or used to select measured windows.
        cells={r['cell_id']:r['cell'] for r in windows}
        windows=[{'phase':'smoke','round':0,'cell_id':i,'arm':'candidate','cell':dict(c,**({'blocks':1} if c['surface']=='tcp' else {'batches':32}))}
                 for i,c in sorted(cells.items())]
    file=out/('smoke.jsonl' if args.action=='smoke' else 'windows.jsonl')
    with file.open('x') as evidence:
        for i,row in enumerate(windows):
            signal.alarm(55)
            try:
                result=window(root,out,plan,row,i)
            except BaseException as error:
                result=dict(row,index=i,complete=False,error=repr(error))
                evidence.write(json.dumps(result,separators=(',',':'))+'\n');evidence.flush()
                raise
            finally:signal.alarm(0)
            evidence.write(json.dumps(result,separators=(',',':'))+'\n');evidence.flush()
            print(json.dumps({'done':i+1,'total':len(windows),'phase':row['phase'],'surface':row['cell']['surface'],'op':row['cell']['op'],'arm':row['arm']}),flush=True)

if __name__=='__main__':main()
