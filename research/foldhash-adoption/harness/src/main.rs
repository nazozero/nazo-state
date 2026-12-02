// Measurement primitives and fixed-workload protocol inherited from #93 native/main.rs.
// Production Store is unmodified; only its existing instance BuildHasher is selected.
use std::{hash::{Hash, Hasher, BuildHasher}, collections::hash_map::RandomState,
    sync::Barrier, time::{Instant,Duration}, hint::black_box};
use nazo_state::Store;
use kevy_embedded::{Store as Kevy,Config};
use hdrhistogram::Histogram;

#[cfg(feature="alloc-count")]
mod allocation {
    use std::{alloc::{GlobalAlloc,Layout,System},cell::Cell};
    thread_local! { static COUNTS: Cell<(bool,u64,u64)> = const {Cell::new((false,0,0))}; }
    pub struct Counter;
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self,l:Layout)->*mut u8 { let p=unsafe{System.alloc(l)}; if !p.is_null(){COUNTS.with(|c|{let(e,n,b)=c.get();if e{c.set((e,n+1,b+l.size() as u64));}});} p }
        unsafe fn dealloc(&self,p:*mut u8,l:Layout){unsafe{System.dealloc(p,l)}}
        unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {let p=unsafe{System.realloc(p,l,n)}; if !p.is_null(){COUNTS.with(|c|{let(e,k,b)=c.get();if e{c.set((e,k+1,b+n as u64));}});} p}
    }
    pub fn start(){COUNTS.with(|c|c.set((true,0,0)));}
    pub fn end()->(u64,u64){COUNTS.with(|c|{let(_,n,b)=c.replace((false,0,0));(n,b)})}
}
#[cfg(feature="alloc-count")]
#[global_allocator] static ALLOC:allocation::Counter=allocation::Counter;

fn rng(s:&mut u64)->u64 { *s=s.wrapping_add(0x9e3779b97f4a7c15); let mut z=*s;z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);z^(z>>31) }
fn pin(core:usize){unsafe{let mut m=std::mem::zeroed();libc::CPU_SET(core,&mut m);assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&m),&m),0);}}
fn cpu()->u64{let mut t=libc::timespec{tv_sec:0,tv_nsec:0};assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64}
fn memory()->(u64,u64){let s=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();let get=|k:&str|s.lines().find_map(|l|l.strip_prefix(k)).unwrap().split_whitespace().next().unwrap().parse::<u64>().unwrap();(get("Rss:"),get("Pss:"))}

trait Key:Hash+Eq+Clone+Send+Sync+'static {fn make(id:usize)->Self;fn bytes(&self)->&[u8]{panic!("Kevy has no generic Rust key API")}}
impl Key for u64 {fn make(id:usize)->Self {let mut x=id as u64;rng(&mut x)}}
impl Key for String {fn make(id:usize)->Self{format!("tenant-{:016x}-key-{:016x}",id%17,u64::make(id))}fn bytes(&self)->&[u8]{self.as_bytes()}}
impl Key for Vec<u8>{fn make(id:usize)->Self{let mut s=id as u64; let len=16;let mut b=Vec::with_capacity(len);while b.len()<len{b.extend_from_slice(&rng(&mut s).to_le_bytes());}b}fn bytes(&self)->&[u8]{self}}
#[derive(Clone,Hash,Eq,PartialEq)] struct Composite {tenant:String, id:u64, tag:Option<u32>}
impl Key for Composite {fn make(id:usize)->Self{Self{tenant:format!("account-{:016x}",id%31),id:u64::make(id),tag:Some((id%13) as u32)}}}
#[derive(Clone,Eq,PartialEq)] struct Stream {id:u64, chunks:Vec<u8>}
impl Hash for Stream {fn hash<H:Hasher>(&self,h:&mut H){h.write_u16(7);h.write_usize(self.chunks.len());for c in self.chunks.chunks(3){h.write(c);}h.write_u128(self.id as u128);}}
impl Key for Stream {fn make(id:usize)->Self{let mut s=id as u64;let mut chunks=vec![0;19+id%73];for b in &mut chunks{*b=rng(&mut s) as u8;}Self{id:id as u64,chunks}}}
#[derive(Clone,Hash,Eq,PartialEq)] struct Prefix {prefix:Vec<u8>,id:u64}
impl Key for Prefix {fn make(id:usize)->Self{Self{prefix:vec![b'X';256],id:u64::make(id)}}}

enum Db<K:Key,S:BuildHasher>{N(Store<K,Vec<u8>,S>),K(Kevy)}
impl<K:Key,S:BuildHasher> Db<K,S> {
 fn get(&self,k:&K)->Option<u64>{match self{Self::N(s)=>s.read(k,|v|v.map(marker)),Self::K(s)=>s.get_with(k.bytes(),|v|v.map(|x|marker_slice(x))).unwrap()}}
 fn set(&self,k:&K,v:&[u8]){match self{Self::N(s)=>drop(s.insert(k.clone(),v.to_vec())),Self::K(s)=>{s.set(k.bytes(),v).unwrap();}}}
 fn renew(&self,k:&K){match self{Self::N(s)=>assert!(s.set_expiration(k,Some(Instant::now()+Duration::from_secs(120)))),Self::K(s)=>assert!(s.expire(k.bytes(),Duration::from_secs(120)).unwrap())}}
 fn take(&self,k:&K)->Option<u64>{match self{Self::N(s)=>s.remove(k).map(|v|marker(&v)),Self::K(s)=>s.getdel(k.bytes()).unwrap().map(|v|marker_slice(&v))}}
 fn pair(&self,a:&K,b:&K)->u64{match self{Self::N(s)=>s.read_many_dyn(&[a,b],|v|v.iter().map(|x|marker(x.unwrap())).fold(0,u64::wrapping_add)).unwrap(),Self::K(s)=>s.atomic_all_shards(|tx|Ok(marker_slice(&tx.get(a.bytes())?.unwrap()).wrapping_add(marker_slice(&tx.get(b.bytes())?.unwrap())))).unwrap()}}
}
fn marker(v:&Vec<u8>)->u64{marker_slice(v)}
fn marker_slice(v:&[u8])->u64{u64::from_le_bytes(v[..8].try_into().unwrap())^u64::from_le_bytes(v[v.len()-8..].try_into().unwrap())}
struct Case {arm:String,kind:String,work:String,n:usize,threads:usize,ops:usize,size:usize,timed:bool,seed:u64,pins:Vec<usize>}
fn schedule(c:&Case,tid:usize,r:u64)->usize{if c.work=="hot"{r as usize%64}else{tid*(c.n/c.threads)+(r as usize%(c.n/c.threads))}}
fn run<K:Key,S:BuildHasher+Send+Sync>(c:&Case,hasher:S){
 let queries:Vec<K>=(0..2*c.n).map(K::make).collect();
 let mut state=c.seed;let samples:[Vec<u8>;2]=std::array::from_fn(|_|(0..c.size).map(|_|rng(&mut state)as u8).collect());
 let db=if c.arm=="kevy"{Db::K(Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()).unwrap())}else{Db::N(Store::with_hasher_and_shards(c.n,256,hasher))};
 let t=Instant::now();let cp=cpu();for k in &queries[..c.n]{db.set(k,&samples[0]);}let build_cpu=cpu()-cp;let build_ns=t.elapsed().as_nanos();
 let mem=memory();let ready=Barrier::new(c.threads+1);let go=Barrier::new(c.threads+1);let done=Barrier::new(c.threads+1);
 let (wall,process,workers)=std::thread::scope(|scope|{
   let hs:Vec<_>=(0..c.threads).map(|tid|{let(db,q,samples,ready,go,done)=(&db,&queries,&samples,&ready,&go,&done);scope.spawn(move||{
     pin(c.pins[tid]);let mut s=c.seed+tid as u64*17387+1;let mut h=Histogram::<u64>::new(3).unwrap();let mut checksum=0u64;
     for i in 0..4096{black_box(db.get(&q[(tid*4096+i)%c.n]));}
     ready.wait();go.wait();#[cfg(feature="alloc-count")] allocation::start();let begin=Instant::now();
     for _ in 0..c.ops{let r=rng(&mut s);let id=schedule(c,tid,r);let k=&q[id];let t=c.timed.then(Instant::now);
       match c.work.as_str(){
        "read"|"hot"=>{checksum=checksum.wrapping_add(black_box(db.get(k)).unwrap());},
        "miss"=>assert!(black_box(db.get(&q[id+c.n])).is_none()),
        "write"=>db.set(k,&samples[(r>>32&1)as usize]),
        "mixed80"|"mixed50"=>{if (r>>40)%100<if c.work=="mixed80"{80}else{50}{checksum=checksum.wrapping_add(black_box(db.get(k)).unwrap());}else{db.set(k,&samples[(r>>32&1)as usize]);}},
        "ttl"=>db.renew(k),
        "take"=>{let old=db.take(k).unwrap();assert!(old==marker(&samples[0])||old==marker(&samples[1]));db.set(k,&samples[(r>>32&1)as usize]);},
        "multi2"=>{checksum=checksum.wrapping_add(db.pair(k,&q[id^1]));},
        _=>panic!("unknown workload")}
       if let Some(t)=t{h.record((t.elapsed().as_nanos()as u64).max(1)).unwrap();}
     }
     let elapsed=begin.elapsed().as_nanos();#[cfg(feature="alloc-count")] let alloc=allocation::end();#[cfg(not(feature="alloc-count"))]let alloc=(0,0);done.wait();(elapsed,h,checksum,alloc)
   })}).collect();ready.wait();let cp=cpu();go.wait();done.wait();let process=cpu()-cp;let ws:Vec<_>=hs.into_iter().map(|x|x.join().unwrap()).collect();(ws.iter().map(|w|w.0).max().unwrap(),process,ws)
 });
 // Reconstruct each independent worker's final state from the same fixed request stream.
 let mut expected=vec![0;c.n];for tid in 0..c.threads{let mut s=c.seed+tid as u64*17387+1;for _ in 0..c.ops{let r=rng(&mut s);let id=schedule(c,tid,r);if matches!(c.work.as_str(),"write"|"take")||(c.work=="mixed80"&&(r>>40)%100>=80)||(c.work=="mixed50"&&(r>>40)%100>=50){expected[id]=(r>>32&1)as usize;}}}
 for (i,k) in queries[..c.n].iter().enumerate(){assert_eq!(db.get(k),Some(marker(&samples[expected[i]])));}for k in &queries[c.n..]{assert_eq!(db.get(k),None);}
 let mut h=Histogram::<u64>::new(3).unwrap();let(mut allocs,mut bytes)=(0,0);for(_,wh,cs,a)in workers{h.add(&wh).unwrap();black_box(cs);allocs+=a.0;bytes+=a.1;}
 let n=c.ops*c.threads;let q=|p|if h.is_empty(){None}else{Some(h.value_at_quantile(p))};let bins:Vec<_>=h.iter_recorded().map(|v|[h.highest_equivalent(v.value_iterated_to()),v.count_at_value()]).collect();
 println!("{}",serde_json::json!({"arm":c.arm,"kind":c.kind,"work":c.work,"keys":c.n,"threads":c.threads,"size":c.size,"timed":c.timed,"seed":c.seed,"ops":n,"wall_ns":wall,"cpu_ns":process,"ops_s":n as f64*1e9/wall as f64,"cpu_ns_op":process as f64/n as f64,"rss_kib":mem.0,"pss_kib":mem.1,"p50_ns":q(0.50),"p95_ns":q(0.95),"p99_ns":q(0.99),"p999_ns":if h.len()>=100000{q(0.999)}else{None},"bins":bins,"allocation_instrumented":cfg!(feature="alloc-count"),"allocations":allocs,"allocated_bytes":bytes,"build_cpu_ns":build_cpu,"build_ns":build_ns,"verified_keys":c.n*2}));
}
fn dispatch<S:BuildHasher+Send+Sync>(c:&Case,h:S){match c.kind.as_str(){"u64"=>run::<u64,S>(c,h),"string"=>run::<String,S>(c,h),"bytes"=>run::<Vec<u8>,S>(c,h),"composite"=>run::<Composite,S>(c,h),"stream"=>run::<Stream,S>(c,h),"prefix"=>run::<Prefix,S>(c,h),_=>panic!("key kind")}}
fn main(){let a:Vec<String>=std::env::args().collect();let c=Case{arm:a[1].clone(),kind:a[2].clone(),work:a[3].clone(),n:a[4].parse().unwrap(),threads:a[5].parse().unwrap(),ops:a[6].parse().unwrap(),size:a[7].parse().unwrap(),timed:a[8]=="latency",seed:a[9].parse().unwrap(),pins:a[10].split(',').map(|x|x.parse().unwrap()).collect()};assert!(c.n>=64&&c.n%c.threads==0);pin(c.pins[c.threads]);if c.arm=="fold"{dispatch(&c,foldhash::fast::RandomState::default())}else{dispatch(&c,RandomState::new())}}
