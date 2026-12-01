// Saturation of a shared counter service. One operation is an integer read or atomic increment.
use hdrhistogram::Histogram;
use kevy_embedded::{AppendFsync, Config, Store as Kevy};
use nazo_state::{Change, DurableStore, Store};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Barrier, OnceLock};
use std::time::{Duration, Instant};

enum Db { Noop, Memory(Store<[u8; 8], i64>), Sync(DurableStore<[u8; 8], i64>), Kevy(Kevy) }
impl Db {
    fn open(engine: &str, mode: &str, dir: &Path, keys: usize) -> Self {
        match (engine,mode) {
            ("noop",_) => Self::Noop,
            ("nazo","memory") => Self::Memory(Store::with_shards(keys,256)),
            ("nazo","sync") => Self::Sync(DurableStore::open_with_shards(dir,256).unwrap()),
            ("kevy",_) => {
                let mut config=Config::default().with_shards(256).with_ttl_reaper_manual();
                if mode=="sync" { config=config.with_persist(dir).with_appendfsync(AppendFsync::Always).with_auto_aof_rewrite(0,64<<20); }
                Self::Kevy(Kevy::open(config).unwrap())
            }
            _=>panic!("unsupported configuration")
        }
    }
    fn call(&self,key:[u8;8],write:bool)->i64 {
        match self {
            Self::Noop => { std::hint::black_box((key,write)); 0 }
            Self::Memory(s) if write => s.update(key,|v| {
                let n=v.map_or(1,|e|e.value+1); (Change::set(n),n)
            }),
            Self::Sync(s) if write => s.update(key,|v| {
                let n=v.map_or(1,|e|e.value+1); (Change::set(n),n)
            }).unwrap(),
            Self::Kevy(s) if write => s.incr(&key).unwrap(),
            Self::Memory(s) => s.read(&key,|v|v.copied().unwrap_or(0)),
            Self::Sync(s) => s.read(&key,|v|v.copied().unwrap_or(0)).unwrap(),
            Self::Kevy(s) => s.get_with(&key,|v|v.map_or(0,|bytes|std::str::from_utf8(bytes).unwrap().parse::<i64>().unwrap())).unwrap()
        }
    }
}
fn mix(mut n:u64)->u64 {
    n=n.wrapping_add(0x9e3779b97f4a7c15);
    n=(n^(n>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n=(n^(n>>27)).wrapping_mul(0x94d049bb133111eb);
    n^(n>>31)
}
fn key_op(j:u64,seed:u64,keys:usize,hot:u64,write:u64)->(usize,bool) {
    let r=mix(j^seed);
    let limit=if r%100<hot {keys.min(4)} else {keys};
    ((mix(r) as usize)%limit,mix(!r)%100<write)
}
fn hist()->Histogram<u64>{ Histogram::new_with_bounds(1,3_600_000_000_000,3).unwrap() }
fn record(h:&mut Histogram<u64>,d:Duration){ h.record(d.as_nanos().max(1) as u64).unwrap(); }
fn quant(h:&Histogram<u64>)->Value {
    json!({"n":h.len(),"p95_ns":h.value_at_quantile(0.95),"p99_ns":h.value_at_quantile(0.99),
    "p999_ns":(h.len()>=100000).then(||h.value_at_quantile(0.999)),"max_ns":h.max()})
}
fn clock()->u64{
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}
fn pin(cpu:usize){
    unsafe {
        let mut set=std::mem::zeroed();libc::CPU_SET(cpu,&mut set);
        assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&set),&set),0);
    }
}
fn pace(due:Instant) {
    let remain=due.saturating_duration_since(Instant::now());
    if remain>Duration::from_micros(50){ std::thread::sleep(remain-Duration::from_micros(30)); }
    while Instant::now()<due {std::hint::spin_loop();}
}
fn mem()->Value{
    let text=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let amount=|name:&str|text.lines().find(|l|l.starts_with(name)).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap();
    json!({"rss_kib":amount("Rss:"),"pss_kib":amount("Pss:")})
}
fn main(){
    let a:Vec<_>=std::env::args().collect();
    assert_eq!(a.len(),11,"engine mode cpu-list keys hot% increment% offered/s(0=unpaced) jobs seed dir");
    let (engine,mode)=(&a[1],&a[2]);
    let cpus:Vec<usize>=a[3].split(',').map(|s|s.parse().unwrap()).collect();
    let (keys,hot,write,rate,jobs,seed)=(a[4].parse::<usize>().unwrap(),a[5].parse::<u64>().unwrap(),a[6].parse::<u64>().unwrap(),
        a[7].parse::<u64>().unwrap(),a[8].parse::<u64>().unwrap(),a[9].parse::<u64>().unwrap());
    assert!(jobs>0 && keys>0 && hot<=100 && write<=100 && !cpus.is_empty());
    let dir=Path::new(&a[10]);
    if mode=="sync" { assert!(dir.read_dir().unwrap().next().is_none()); }
    let db=Db::open(engine,mode,dir,keys);
    // Materialize all keys before measured reads, including initially cold keys.
    if engine!="noop"{for i in 0..keys { assert_eq!(db.call((i as u64).to_le_bytes(),true),1); }}
    let lanes=cpus.len();
    let ready=Barrier::new(lanes+1);
    let go=Barrier::new(lanes+1);
    let origin=OnceLock::<Instant>::new();
    let (rows,cpu_ns,before,after)=std::thread::scope(|sc|{
        let mut threads=Vec::new();
        for (lane,&cpu) in cpus.iter().enumerate(){
            let (db,ready,go,origin)=(&db,&ready,&go,&origin);
            threads.push(sc.spawn(move||{
                pin(cpu);
                let mut counts=vec![0u64;keys];
                let warm=if mode=="sync"{8}else{4096};
                for j in 0..warm {
                    let (i,w)=key_op((j*lanes+lane) as u64,!seed,keys,hot,write);
                    std::hint::black_box(db.call((i as u64).to_le_bytes(),w));
                    counts[i]+=w as u64;
                }
                let mut hs=[hist(),hist(),hist(),hist()];
                let mut first=Value::Null;
                let mut ontime=0;
                ready.wait();go.wait();let start=*origin.get().unwrap();
                pace(start);
                let mut prev=start;
                let mut first_start=None;
                for j in (lane as u64..jobs).step_by(lanes) {
                    let due=if rate==0{prev}else{start+Duration::from_nanos((j as u128*1_000_000_000/rate as u128) as u64)};
                    let prep=Instant::now();
                    let (i,w)=key_op(j,seed,keys,hot,write);
                    let key=(i as u64).to_le_bytes();
                    let prepared=Instant::now();
                    if rate>0 && prepared<due {pace(due);}
                    let entered=Instant::now();
                    first_start.get_or_insert(entered);
                    let reply=db.call(key,w);
                    let done=Instant::now();
                    if engine!="noop"{assert!(reply>0);}
                    counts[i]+=w as u64;
                    let q=entered.saturating_duration_since(due);
                    record(&mut hs[0],prepared-prep);
                    record(&mut hs[1],done-entered);
                    record(&mut hs[2],q);
                    record(&mut hs[3],done.saturating_duration_since(due));
                    if rate>0 && done<=start+Duration::from_nanos((jobs as u128*1_000_000_000/rate as u128) as u64){ontime+=1;}
                    if rate>0 && first.is_null() && prev<=due && done.duration_since(due)>=Duration::from_micros(50){
                        let ns=|t:Instant|t.duration_since(start).as_nanos() as u64;
                        first=json!({"job":j,"due_ns":ns(due),"prev_end_ns":ns(prev),"generator_start_ns":ns(prep),"prepared_ns":ns(prepared),"api_enter_ns":ns(entered),"api_end_ns":ns(done)});
                    }
                    prev=done;
                }
                (hs,counts,ontime,prev,first,first_start.unwrap())
            }));
        }
        ready.wait();
        let before=mem();
        let tick=clock();
        origin.set(Instant::now()+Duration::from_micros(100)).unwrap();
        go.wait();
        let rows:Vec<_>=threads.into_iter().map(|h|h.join().unwrap()).collect();
        (rows,clock()-tick,before,mem())
    });
    let start=*origin.get().unwrap();
    let last=rows.iter().map(|r|r.3).max().unwrap();
    let exec_ns=(last-start).as_nanos() as u64;
    let schedule_ns=if rate>0{((jobs as u128)*1_000_000_000/(rate as u128)) as u64}else{0};
    let mut hs=[hist(),hist(),hist(),hist()];let mut expected=vec![1u64;keys];
    let mut within=0;let mut first=Vec::new();let mut starts=Vec::new();
    for (hh,counts,on,_,event,entered) in rows {
        for (total,h) in hs.iter_mut().zip(hh){total.add(h).unwrap();}
        for (all,n) in expected.iter_mut().zip(counts){*all+=n;}
        within+=on;first.push(event);starts.push((entered-start).as_nanos() as u64);
    }
    let verify=|d:&Db| if engine!="noop"{for (i,&n) in expected.iter().enumerate(){assert_eq!(d.call((i as u64).to_le_bytes(),false),n as i64);}};
    verify(&db);drop(db);
    if mode=="sync"{verify(&Db::open(engine,mode,dir,keys));}
    assert_eq!(hs[1].len(),jobs);
    println!("{}",json!({"engine":engine,"mode":mode,"cpus":cpus,"keys":keys,"hot_pct":hot,"increment_pct":write,
        "rate":rate,"jobs":jobs,"seed":seed,"windows":1,"baseline_unpaced":rate==0,
        "cpu_ns":cpu_ns,"before":before,"after":after,"request_wall_ns":exec_ns,"schedule_ns":schedule_ns,"within":within,
        "generator":quant(&hs[0]),"api":quant(&hs[1]),"pre_api":quant(&hs[2]),"e2e":quant(&hs[3]),
        "first_new_50us_by_lane":first,"first_api_start_ns":starts,"oracle_keys":if engine=="noop"{0}else{keys},"verified_reopen":mode=="sync"}));
}
