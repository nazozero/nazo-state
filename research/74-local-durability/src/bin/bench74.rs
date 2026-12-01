use hdrhistogram::Histogram;
use kevy_embedded::{AppendFsync,Config as KevyConfig,Store as Kevy};
use nazo_local_durability::{Change,Layout,DurableStore as Local};
use nazo_state::DurableStore;
use serde_json::{Value,json};
use std::error::Error;
use std::io::{self,Write};
use std::path::{Path,PathBuf};
use std::sync::{Barrier,mpsc};
use std::time::{Duration,Instant};

mod adapter {
    pub(super) type Key=[u8;16];
    pub(super) type Res<T>=Result<T,Box<dyn std::error::Error+Send+Sync>>;
}
#[allow(dead_code)]
#[path="../wire.rs"]
mod wire;
#[allow(dead_code)]
#[path="../../../../acceptance/closed/resources.rs"]
mod resources;
use adapter::Res;

struct C {
    engine:String,path:PathBuf,keys:usize,size:usize,threads:usize,n:usize,step:usize,offset:usize,
    address:String,pid:Option<u32>,prime:usize,seed:u64,cores:Vec<usize>,aux:usize,
}
enum Engine {
    Local(Local<u64,Vec<u8>>),
    Nazo(DurableStore<u64,Vec<u8>>),
    Bytes(DurableStore<Vec<u8>,Vec<u8>>),
    Kevy(Kevy),
    Remote(String),
}

impl Engine {
    fn open(c:&C)->Res<Self>{
        std::fs::create_dir_all(&c.path)?;
        let file=c.path.join("state");
        Ok(match c.engine.as_str() {
            "local4"|"local1"|"grow4"=>Self::Local(Local::open_layout(&file,256,Layout{
                lanes: if c.engine=="local1" {1} else {4},
                bytes_per_lane:24*1024*1024,witnesses_per_lane:8192,preinitialize:c.engine!="grow4",
            })?),
            "af3"=>Self::Nazo(DurableStore::open(&file)?),
            "af3bytes"=>Self::Bytes(DurableStore::open(&file)?),
            "kevy"=>Self::Kevy(Kevy::open(KevyConfig::default().with_shards(256).with_ttl_reaper_manual()
                .with_persist(&c.path).with_appendfsync(AppendFsync::Always).with_auto_aof_rewrite_disabled())?),
            "redis"|"valkey"=>Self::Remote(c.address.clone()),
            _=>return Err(io::Error::other("unknown engine").into()),
        })
    }
    fn client(&self)->Res<Client<'_>> {
        let net=if let Self::Remote(address)=self{Some(wire::Wire::connect(address)?)}else{None};
        Ok(Client{engine:self,net})
    }
    fn pair(&self,version:u64,size:usize)->Res<()> {
        let mut a=vec![0;size];let mut b=vec![0;size];
        stamp(&mut a,0,version);stamp(&mut b,1,version);
        match self {
            Self::Local(e)=>e.transaction([0,1],|v|{
                if version>1 { assert!(v.iter().enumerate().all(|(i,v)|
                    v.is_some_and(|x| matches_stamp(x.value,i as u64,version-1)))); }
                ([Change::set(a),Change::set(b)],())
            })?,
            Self::Nazo(e)=>e.transaction([0,1],|v|{
                if version>1 { assert!(v.iter().enumerate().all(|(i,v)|
                    v.is_some_and(|x| matches_stamp(x.value,i as u64,version-1)))); }
                ([nazo_state::Change::set(a),nazo_state::Change::set(b)],())
            })?,
            _=>return Err(io::Error::other("two-key durable comparison unsupported for this adapter").into()),
        }
        Ok(())
    }
    fn stats(&self)->Value {
        if let Self::Local(e)=self {
            let c=e.counters();
            json!({"batches":c.batches,"transactions":c.transactions,"payload_bytes":c.payload_bytes,
                "witness_bytes":c.witness_bytes,"checkpoint_bytes":c.checkpoint_bytes,"checkpoints":c.checkpoints,
                "recovery_witness_bytes":c.recovery_witness_bytes,"recovery_payload_bytes":c.recovery_payload_bytes,
                "recovery_frames":c.recovery_frames,"recovery_snapshot_bytes":c.recovery_snapshot_bytes})
        }else{Value::Null}
    }
    fn checkpoint(&self)->Res<()> {
        match self {
            Self::Local(e)=>e.checkpoint()?,
            Self::Nazo(e)=>e.checkpoint()?,
            Self::Bytes(e)=>e.checkpoint()?,
            Self::Kevy(e)=>{e.rewrite_aof()?;}
            Self::Remote(_)=>return Err(io::Error::other("maintenance runs in server controller").into()),
        }
        Ok(())
    }
}
struct Client<'a> { engine:&'a Engine,net:Option<wire::Wire> }
impl Client<'_>{
    fn put(&mut self,k:u64,v:&[u8])->Res<()>{
        match self.engine {
            Engine::Local(e)=>{drop(e.insert(k,v.to_vec())?);}
            Engine::Nazo(e)=>{drop(e.insert(k,v.to_vec())?);}
            Engine::Bytes(e)=>{drop(e.insert(k.to_le_bytes().to_vec(),v.to_vec())?);}
            Engine::Kevy(e)=>{assert!(e.set(&k.to_le_bytes(),v)?);}
            Engine::Remote(_)=>self.net.as_mut().unwrap().simple(&[b"SET",&k.to_le_bytes(),v],b"OK")?,
        }
        Ok(())
    }
    fn read<R>(&mut self,k:u64, f:impl FnOnce(Option<&[u8]>)->R)->Res<R>{
        Ok(match self.engine{
            Engine::Local(e)=>e.read(&k,|b|f(b.map(Vec::as_slice)))?,
            Engine::Nazo(e)=>e.read(&k,|b|f(b.map(Vec::as_slice)))?,
            Engine::Bytes(e)=>e.read(k.to_le_bytes().as_slice(),|b|f(b.map(Vec::as_slice)))?,
            Engine::Kevy(e)=>e.get_with(&k.to_le_bytes(),f)?,
            Engine::Remote(_)=>f(self.net.as_mut().unwrap().bulk(&[b"GET",&k.to_le_bytes()])?),
        })
    }
    fn remove(&mut self,k:u64)->Res<bool>{
        Ok(match self.engine {
            Engine::Local(e)=>e.remove(k)?.is_some(),
            Engine::Nazo(e)=>e.remove(k)?.is_some(),
            Engine::Bytes(e)=>e.remove(k.to_le_bytes().to_vec())?.is_some(),
            Engine::Kevy(e)=>e.del(&[&k.to_le_bytes()])?==1,
            Engine::Remote(_)=>self.net.as_mut().unwrap().integer(&[b"DEL",&k.to_le_bytes()])?==1,
        })
    }
}
fn stamp(b:&mut [u8],k:u64,v:u64){
    b[..8].copy_from_slice(&k.to_le_bytes());
    b[8..16].copy_from_slice(&v.to_le_bytes());
    let body=(k as u8).wrapping_add((v as u8).wrapping_mul(29));
    b[16..].fill(body);
}
fn matches_stamp(b:&[u8],k:u64,v:u64)->bool {
    b.len()>=16 && b[..8]==k.to_le_bytes() && b[8..16]==v.to_le_bytes()
}
fn ns(t:Instant)->u64 { t.elapsed().as_nanos() as u64 }
fn cpu_ns()->u64{
    let mut x=unsafe{std::mem::zeroed::<libc::timespec>()};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut x)},0);
    x.tv_sec as u64*1_000_000_000+x.tv_nsec as u64
}
fn pin(core:usize){
    // Only benchmark thread placement uses libc.
    let mut set=unsafe{std::mem::zeroed::<libc::cpu_set_t>()};
    unsafe {libc::CPU_SET(core,&mut set);}
    assert_eq!(unsafe{libc::sched_setaffinity(0,std::mem::size_of_val(&set),&set)},0);
}
fn rng(state:&mut u64)->u64{
    *state=state.wrapping_add(0x9e3779b97f4a7c15);
    let z=(*state^(*state>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);
    z^(z>>31)
}
fn clock_hist(h:&Histogram<u64>)->Value {
    let p=|q|(!h.is_empty()).then(||h.value_at_quantile(q));
    json!({"samples":h.len(),"p95_ns":p(0.95),"p99_ns":p(0.99),"p999_ns":(h.len()>=100000).then(||h.value_at_quantile(0.999)),
        "bins":h.iter_recorded().map(|x|[x.value_iterated_to(),x.count_since_last_iteration()]).collect::<Vec<_>>()})
}
struct Lane { versions:Vec<u64>,hist:Histogram<u64> }
fn combined(cli:resources::Usage,srv:Option<resources::Usage>)->resources::Usage{
    if let Some(s)=srv {
        resources::Usage{rss_kib:cli.rss_kib.zip(s.rss_kib).map(|(x,y)|x+y),
            pss_kib:cli.pss_kib.zip(s.pss_kib).map(|(x,y)|x+y),..cli}
    } else { cli }
}
fn measure(c:&C,engine:&Engine,initial:&mut [u64],write:bool, n:usize, sample:usize)->Res<Value>{
    let ticks=resources::ticks_per_second()?;
    let ready=Barrier::new(c.threads+1);
    let go=Barrier::new(c.threads+1);
    let (tx,rx)=mpsc::channel();
    let mut peak=resources::Peaks::default();
    let mut completed=Vec::new();
    let (wall,host_cpu,srv_cpu)=std::thread::scope(|scope| -> Res<_>{
        for i in 0..c.threads{
            let (tx,ready,go)=(tx.clone(),&ready,&go);
            let mut versions:Vec<_>=initial.iter().skip(i).step_by(c.threads).copied().collect();
            let mut session=engine.client()?;
            scope.spawn(move||{
                let run=||->Res<Lane>{
                    pin(c.cores[i]);
                    let mut h=Histogram::new_with_bounds(1,60_000_000_000,3)?;
                    let mut state=c.seed^((i as u64+1)*0x2000_74);
                    state=state.wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(c.offset as u64));
                    let mut sampling=c.seed ^ (0xcc35+i as u64);
                    let mut offset=0;
                    let mut data=vec![0;c.size];
                    ready.wait();go.wait();
                    for j in 0..n/c.threads{
                        let index=rng(&mut state) as usize%versions.len();
                        let key=(index*c.threads+i) as u64;
                        if sample!=0 && j%sample==0 { offset=rng(&mut sampling) as usize%sample; }
                        let mark=(sample!=0 && j%sample==offset).then(Instant::now);
                        if write{
                            versions[index]^=1;
                            stamp(&mut data,key,versions[index]);
                            session.put(key,&data)?;
                        }else{
                            assert!(session.read(key,|v|v.is_some_and(|v|matches_stamp(v,key,versions[index])))?);
                        }
                        if let Some(t)=mark{h.record(ns(t).max(1))?;}
                    }
                    Ok(Lane{versions,hist:h})
                };
                let _=tx.send(run());
            });
        }
        drop(tx);
        ready.wait();
        let pack=||c.pid.map(|p|resources::usage(p,ticks));
        let before=pack();peak.observe(combined(resources::usage(std::process::id(),ticks),before));
        let began=Instant::now();let start_cpu=cpu_ns();
        go.wait();
        while completed.len()<c.threads {
            match rx.recv_timeout(Duration::from_millis(100)){
                Ok(r)=>completed.push(r?),
                Err(mpsc::RecvTimeoutError::Timeout)=>peak.observe(combined(resources::usage(std::process::id(),ticks),pack())),
                Err(_)=>return Err(io::Error::other("missing worker").into()),
            }
        }
        let elapsed=ns(began);
        let proc_cpu=cpu_ns()-start_cpu;
        let after=pack();
        peak.observe(combined(resources::usage(std::process::id(),ticks),after));
        let server_cpu=match (before,after) {
            (Some(a),Some(b))=>((b.cpu_seconds.ok_or("missing server cpu")?-a.cpu_seconds.ok_or("missing server cpu")?)*1e9).round()as u64,
            _=>0,
        };
        Ok((elapsed,proc_cpu,server_cpu))
    })?;
    let mut h=Histogram::new_with_bounds(1,60_000_000_000,3)?;
    for lane in completed {
        h.add(&lane.hist)?;
        // Convert lane deltas using a separate deterministic walk for the oracle below.
        assert_eq!(lane.versions.len(),c.keys/c.threads);
    }
    if write {
        for i in 0..c.threads {
            let mut state=c.seed^((i as u64+1)*0x2000_74);
            state=state.wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(c.offset as u64));
            for _ in 0..n/c.threads {
                let k=(rng(&mut state) as usize%(c.keys/c.threads))*c.threads+i;
                initial[k]^=1;
            }
        }
    }
    Ok(json!({"n":n,"wall_ns":wall,"cpu_ns":host_cpu+srv_cpu,"client_cpu_ns":host_cpu,"server_cpu_ns":srv_cpu,
        "rss_kib":peak.rss_kib,"pss_kib":peak.pss_kib,"hist":clock_hist(&h)}))
}

fn write_measure(c:&C,e:&Engine, versions:&mut [u64])->Res<Value>{
    if !matches!(e,Engine::Local(_)) || c.n<=4096 {
        return measure(c,e,versions,true,c.n,c.step);
    }
    let start=Instant::now();
    let c0=cpu_ns();
    let mut active_ns=0;let mut active_cpu_ns=0;let mut maintenance_ns=0;let mut maintenance_cpu_ns=0;
    let mut rss_kib=0;let mut pss_kib=0;
    let mut h=Histogram::new_with_bounds(1,60_000_000_000,3)?;
    let mut pauses=Vec::new();
    for (i,offset) in (0..c.n).step_by(4096).enumerate() {
        if i>0 {
            let t=Instant::now();let a=cpu_ns();
            e.checkpoint()?;
            let elapsed=ns(t);
            pauses.push(elapsed);maintenance_ns+=elapsed;maintenance_cpu_ns+=cpu_ns()-a;
        }
        let mut window=C{engine:c.engine.clone(),path:c.path.clone(),keys:c.keys,size:c.size,threads:c.threads,n:c.n,
            step:c.step,offset:0,address:c.address.clone(),pid:c.pid,prime:c.prime,seed:c.seed,cores:c.cores.clone(),aux:c.aux};
        // Window boundaries retain the same deterministic per-thread stream as the unlimited baseline.
        window.offset=offset/c.threads;
        let j=measure(&window,e,versions,true,(c.n-offset).min(4096),c.step)?;
        active_ns+=j["wall_ns"].as_u64().unwrap();
        active_cpu_ns+=j["cpu_ns"].as_u64().unwrap();
        rss_kib=rss_kib.max(j["rss_kib"].as_u64().unwrap_or(0));
        pss_kib=pss_kib.max(j["pss_kib"].as_u64().unwrap_or(0));
        for item in j["hist"]["bins"].as_array().unwrap() {
            h.record_n(item[0].as_u64().unwrap(),item[1].as_u64().unwrap())?;
        }
    }
    let end=ns(start);let cpu=cpu_ns()-c0;
    Ok(json!({"n":c.n,"wall_ns":end,"cpu_ns":cpu,"client_cpu_ns":cpu,"server_cpu_ns":0,"active_ns":active_ns,
        "active_cpu_ns":active_cpu_ns,"maintenance_ns":maintenance_ns,"maintenance_cpu_ns":maintenance_cpu_ns,
        "maintenance_pauses_ns":pauses,"rss_kib":rss_kib,"pss_kib":pss_kib,"hist":clock_hist(&h)}))
}

fn audit(e:&Engine,c:&C,versions:&[u64])->Res<()>{
    let mut cli=e.client()?;let mut buf=vec![0;c.size];
    for (key,&v) in versions.iter().enumerate(){
        stamp(&mut buf,key as u64,v);
        if !cli.read(key as u64,|x|x==Some(buf.as_slice()))? {
            return Err(format!("key {key} version {v} did not match").into());
        }
    }
    Ok(())
}
fn exec(c:&C, mode:&str,arg:Option<&str>)->Res<Value>{
    let opened=Instant::now();let open_cpu_start=cpu_ns();
    let e=Engine::open(c)?;
    let open_ns=ns(opened);
    let cpu_open_ns=cpu_ns()-open_cpu_start;
    let mut cli=e.client()?;
    match mode {
        "run"=>{
            let mut data=vec![0;c.size];
            let mut versions=vec![0;c.keys];
            let init=Instant::now();let c0=cpu_ns();
            for v in 0..=c.prime{
                for k in 0..c.keys{
                    stamp(&mut data,k as u64,v as u64&1);
                    cli.put(k as u64,&data)?;
                    versions[k]=v as u64&1;
                }
            }
            let init_ns=ns(init);let init_cpu_ns=cpu_ns()-c0;
            let reads_plain=measure(c,&e,&mut versions,false,131072,0)?;
            let reads=measure(c,&e,&mut versions,false,131072,1)?;
            let before=e.stats();
            let writes=write_measure(c,&e,&mut versions)?;
            let after=e.stats();
            let checked=Instant::now();audit(&e,c,&versions)?;
            Ok(json!({"engine":c.engine,"keys":c.keys,"value_bytes":c.size,"threads":c.threads,"seed":c.seed,
                "sample":c.step,"prime":c.prime,"open_ns":open_ns,"init_ns":init_ns,"init_cpu_ns":init_cpu_ns,"init_ops":(1+c.prime)*c.keys,
                "open_cpu_ns":cpu_open_ns,"before":before,"after":after,"read_plain":reads_plain,"read":reads,"write":writes,"verified_keys":c.keys,"audit_ns":ns(checked),"versions":versions,"errors":0}))
        }
        "read"=>{
            let v:Vec<u64>=serde_json::from_str(arg.ok_or("expected version list")?)?;
            assert_eq!(v.len(),c.keys);
            audit(&e,c,&v)?;
            Ok(json!({"open_ns":open_ns,"open_cpu_ns":cpu_open_ns,"recovery_counters":e.stats(),"verified_keys":v.len(),"errors":0}))
        }
        "checkpoint"=>{
            let v:Vec<u64>=serde_json::from_str(arg.ok_or("expected version list")?)?;
            audit(&e,c,&v)?;
            let started=Instant::now();let c0=cpu_ns();
            e.checkpoint()?;
            let took=ns(started);let used=cpu_ns()-c0;
            audit(&e,c,&v)?;
            Ok(json!({"open_ns":open_ns,"checkpoint_ns":took,"checkpoint_cpu_ns":used,"counters":e.stats(),"verified_keys":v.len(),"errors":0}))
        }
        "cleanup"=>{
            let v:Vec<u64>=serde_json::from_str(arg.ok_or("expected version list")?)?;
            audit(&e,c,&v)?;
            let t=Instant::now();let c0=cpu_ns();
            for k in 0..c.keys{assert!(cli.remove(k as u64)?);}
            let delete_ns=ns(t);let delete_cpu_ns=cpu_ns()-c0;
            for k in 0..c.keys{assert!(cli.read(k as u64,|b|b.is_none())?);}
            let t=Instant::now();let c0=cpu_ns();
            if !matches!(e,Engine::Remote(_)){e.checkpoint()?;}
            Ok(json!({"delete_ns":delete_ns,"delete_cpu_ns":delete_cpu_ns,"checkpoint_ns":ns(t),
                "checkpoint_cpu_ns":cpu_ns()-c0,"verified_absent":c.keys,"errors":0}))
        }
        "empty"=>{
            for k in 0..c.keys { assert!(cli.read(k as u64,|b|b.is_none())?); }
            Ok(json!({"open_ns":open_ns,"verified_absent":c.keys,"errors":0}))
        }
        "crash-writer"=>{
            for v in 1..=1000{
                e.pair(v,c.size)?;
                println!("ACK {v}");
                io::stdout().flush()?;
                std::thread::sleep(Duration::from_micros(200));
            }
            Ok(json!({}))
        }
        "crash-read"=>{
            let version=cli.read(0,|x|x.map(|b|u64::from_le_bytes(b[8..16].try_into().unwrap())))?;
            let mut p=vec![0;c.size];
            for k in 0..=1{
                if let Some(v)=version{
                    stamp(&mut p,k,v);
                    assert!(cli.read(k,|x|x==Some(p.as_slice()))?);
                }else{assert!(cli.read(k,|x|x.is_none())?);}
            }
            Ok(json!({"version":version.unwrap_or(0),"keys":2}))
        }
        _=>Err(io::Error::other("unknown command").into()),
    }
}
fn main()->Result<(),Box<dyn Error+Send+Sync>>{
    let a:Vec<_>=std::env::args().collect();
    if a.len()<15{return Err(io::Error::other("bench74 MODE ENGINE PATH KEYS VALUE_BYTES THREADS OPS SAMPLE ADDRESS SERVER_PID PRIME SEED CPUS AUX [VERSIONS]").into());}
    let c=C{engine:a[2].clone(),path:Path::new(&a[3]).into(),keys:a[4].parse()?,size:a[5].parse()?,threads:a[6].parse()?,
        n:a[7].parse()?,step:a[8].parse()?,offset:0,address:a[9].clone(),pid:Some(a[10].parse()?).filter(|&n|n!=0),prime:a[11].parse()?,
        seed:a[12].parse()?,cores:a[13].split(',').map(str::parse).collect::<Result<_,_>>()?,aux:a[14].parse()?};
    assert!(c.threads.is_power_of_two() && c.keys.is_multiple_of(c.threads) && c.size>=16);
    assert!(c.n.is_multiple_of(c.threads) && (c.step==0 || (c.n/c.threads).is_multiple_of(c.step)));
    pin(c.aux);
    println!("{}",exec(&c,&a[1],a.get(15).map(String::as_str))?);
    Ok(())
}
