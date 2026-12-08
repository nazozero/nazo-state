"""Re-use #147's verified publication observer; the extra routes select disjoint keys before timing."""
import csv
import itertools
import os
from pathlib import Path
import statistics
import subprocess
import sys
import zipfile


def prepare(root, archive):
    with zipfile.ZipFile(archive) as z:
        src=z.read('handoff/fair.rs').decode()
    def replace(old,new):
        nonlocal src
        assert src.count(old)==1,old
        src=src.replace(old,new)

    # Compile this accessor only in the two disposable study worktrees.
    # The timed operation continues to go through the unchanged public methods.
    with (root/'src/byte_memory/mod.rs').open('a') as f:
        f.write('''
impl ByteStore {
    pub fn study_route(&self, k:&[u8])->usize { self.write_route(k).1 }
    pub fn study_layout(&self) -> [usize; 6] {
        let lock=&self.shards[0].table;
        let row=lock.read();
        let part=std::ptr::from_ref(&*row).addr();
        // Only observe the address. The lock is never manipulated through this reference.
        let raw=std::ptr::from_ref(unsafe {lock.raw()}).addr();
        [std::mem::size_of::<Shard>(),std::mem::align_of::<Shard>(),std::mem::size_of::<Table>(),
         std::mem::align_of::<Table>(),raw.abs_diff(part),usize::from(raw/64==part/64)]
    }
}
''')
    replace('let keys: Vec<_> = (0..nkeys).map(|i| key(i, seed)).collect();','''let shape=env::var("HANDOFF_SHAPE").unwrap();
    let independent = shape=="same-shard" || shape=="distinct-shard";
    let reader=shape=="read-write";
    let mut keys: Vec<_> = (0..nkeys).map(|i| key(i, seed)).collect();
    if independent {
        assert_eq!(nkeys,2);
        let first=db.study_route(&keys[0]);
        keys[1]=(1..65536).map(|i|key(i,seed)).find(|k|(db.study_route(k)==first)==(shape=="same-shard")).unwrap();
        assert_ne!(keys[0],keys[1]);
    }
    eprintln!("LAYOUT {:?} ROUTES {:?}", db.study_layout(),keys.iter().map(|k|db.study_route(k)).collect::<Vec<_>>());''')
    replace('row.id = (mix((t * per + j) as u64 ^ seed) % keys.len() as u64) as u16;',
            'row.id = if independent { t as u16 } else { (mix((t * per + j) as u64 ^ seed) % keys.len() as u64) as u16 };')
    replace('row.seq = inc(&keys[row.id as usize]) as u32;', '''row.seq = if reader && t==1 {
                            db.read(&keys[row.id as usize],|v|std::str::from_utf8(v.unwrap()).unwrap().parse::<u32>().unwrap())
                        } else { inc(&keys[row.id as usize]) as u32 };''')
    replace('''for row in rows.iter().flatten() {
        counts[row.id as usize] += 1;
    }''','''for (t,events) in rows.iter().enumerate() {
        if reader && t==1 {
            assert!(events.windows(2).all(|r|r[0].seq<=r[1].seq));
            assert!(events.iter().all(|r|r.seq<=per as u32));
        } else {for row in events {counts[row.id as usize]+=1}}
    }
    if independent {assert_eq!(counts,[per,per]);}
    if reader {assert_eq!(counts,[per]);}''')
    replace('for (t, rows) in rows.iter().enumerate() {','''for (t, rows) in rows.iter().enumerate() {
        if reader && t==1 {continue}''')
    replace('let total:usize=kept.iter().sum(); let run_count=runs.len();','''let total:usize=kept.iter().sum(); let run_count=runs.len();
    for (t,data) in rows.iter().enumerate() {
        let mut service:Vec<_>=data.iter().filter(|v|v.end!=0).map(|v|v.end-v.begin).collect();
        let mut latency:Vec<_>=data.iter().filter(|v|v.end!=0).map(|v|v.end-if rate!=0 {v.due} else {v.begin}).collect();
        service.sort_unstable();latency.sort_unstable();
        eprintln!("WORKER {} {} {} {} {}",t,q(&service,990),q(&service,999),q(&latency,990),q(&latency,999));
    }
    if independent || reader {assert_eq!(run_count,0);runs.push(0)} else {assert!(run_count>0);}''')
    replace('total as f64/run_count as f64','total as f64/run_count.max(1) as f64')
    replace('kept[0] as f64/total as f64','kept[0] as f64/total.max(1) as f64')
    ex=root/'examples/handoff148.rs';ex.parent.mkdir(exist_ok=True);ex.write_text(src)


def measure(binaries):
    cpus=sorted(os.sched_getaffinity(0))[:2]
    assert len(cpus)==2 and max(cpus)<64
    names='ops samples qps cpu_ns_op service_p99_ns service_p999_ns e2e_p99_ns e2e_p999_ns owner_runs owner_mean owner_p99 owner_p999 owner_max worker0_share'.split()
    with open('handoff-windows.csv','w') as f:
        w=csv.writer(f);w.writerow(['round','arm','shape','offered',*names,'w0_service_p99','w0_service_p999','w0_e2e_p99','w0_e2e_p999','w1_service_p99','w1_service_p999','w1_e2e_p99','w1_e2e_p999','layout_and_routes'])
        for shape,rate in itertools.product(['shared','read-write','distinct-shard','same-shard'],[0,1_000_000]):
            summaries=[]
            for i,order in enumerate(['AXB','BXA','XBA','ABX','BAX','XAB']):
                pair={}
                for arm in order:
                    exe=binaries[arm=='B']
                    args=[exe,'decimal',*map(str,cpus),'524288' if rate==0 else '65536',
                          '2' if shape.endswith('shard') else '1',str(rate),str(0x33c0ffee+313*i)]
                    result=subprocess.run(args,text=True,capture_output=True,env=dict(os.environ,HANDOFF_SHAPE=shape))
                    if result.returncode:raise RuntimeError(result.stderr)
                    layout,*workers=result.stderr.strip().splitlines()
                    data=result.stdout.strip().split(',')
                    assert len(data)==len(names) and len(workers)==2
                    worker=[int(n) for line in workers for n in line.split()[2:]]
                    assert len(worker)==8
                    w.writerow([i,arm,shape,rate,*data,*worker,layout]);f.flush()
                    pair[arm]=dict(zip(names,map(float,data)),writer_p999=worker[1],reader_p999=worker[5])
                    if i==0 and rate==0 and shape in ['shared','same-shard','distinct-shard']:
                        print(arm,shape,layout,flush=True)
                summaries.append(pair)
            for k in ['qps','cpu_ns_op','service_p99_ns','service_p999_ns','e2e_p99_ns','e2e_p999_ns']+(['owner_mean','owner_p999'] if shape=='shared' else (['writer_p999','reader_p999'] if shape=='read-write' else [])):
                # A zero length is possible only if neither writer overlaps, which the shared driver rejects.
                relative=[r['B'][k]/(r['A'][k]*r['X'][k])**.5 for r in summaries]
                repeat=[r['X'][k]/r['A'][k] for r in summaries]
                print('HANDOFF',shape,rate,k,'medians-A-B',round(statistics.median(r['A'][k] for r in summaries),3),
                      round(statistics.median(r['B'][k] for r in summaries),3),'paired',round(statistics.median(relative),3),
                      'control-range',round(min(repeat),3),round(max(repeat),3),flush=True)


if __name__=='__main__':
    if sys.argv[1]=='prepare':
        prepare(Path(sys.argv[2]),sys.argv[3])
    else:
        measure(sys.argv[2:4])
