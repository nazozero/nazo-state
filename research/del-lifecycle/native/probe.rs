use nazo_state::Store;
use std::alloc::{GlobalAlloc, Layout, System};
use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const KEYS: usize = 208_192;
const WARM: usize = 4_096;
const MEASURED: usize = 100_000;
const WORKERS: usize = 4;
const SHARDS: usize = 64;
const PHASES: usize = 4;
const _: () = assert!(KEYS == (WARM + MEASURED) * 2);

fn key(i: usize) -> [u8; 16] {
    let mut k = *b"nazo-key00000000";
    k[8..].copy_from_slice(&(i as u64).to_le_bytes());
    k
}
fn mix(mut x: u64) -> u64 {
    x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);
    x^(x>>31)
}
fn value(i: usize) -> [u8; 64] {
    let mut b=[0;64];
    let mut r=mix((i as u64)^0x5041594c4f414431);
    for chunk in b.chunks_mut(8) {
        r=r.wrapping_add(0x9e3779b97f4a7c15);
        chunk.copy_from_slice(&mix(r).to_le_bytes());
    }
    b[..8].copy_from_slice(&(i as u64).to_le_bytes());
    b[56..].copy_from_slice(&0u64.to_le_bytes());
    b
}

const COUNT_FIELDS:usize=9;
const BINS:usize=513;
static ACTIVE:AtomicBool=AtomicBool::new(false);
static COUNTS:[AtomicU64;COUNT_FIELDS]=[const {AtomicU64::new(0)};COUNT_FIELDS];
static ALLOC_SIZE:[AtomicU64;BINS]=[const {AtomicU64::new(0)};BINS];
static FREE_SIZE:[AtomicU64;BINS]=[const {AtomicU64::new(0)};BINS];
#[global_allocator]
static ALLOC: ProbeAlloc=ProbeAlloc;

struct ProbeAlloc;
fn account(ix:usize,bytes:usize) {
    COUNTS[ix].fetch_add(1,Relaxed);
    COUNTS[ix+1].fetch_add(bytes as u64,Relaxed);
}
unsafe impl GlobalAlloc for ProbeAlloc {
    unsafe fn alloc(&self,layout:Layout)->*mut u8 {
        let p=unsafe {System.alloc(layout)};
        if ACTIVE.load(Relaxed)&&!p.is_null(){
            account(0,layout.size());
            ALLOC_SIZE[layout.size().min(512)].fetch_add(1,Relaxed);
        }
        p
    }
    unsafe fn alloc_zeroed(&self,layout:Layout)->*mut u8 {
        let p=unsafe {System.alloc_zeroed(layout)};
        if ACTIVE.load(Relaxed)&&!p.is_null(){
            account(2,layout.size());
            ALLOC_SIZE[layout.size().min(512)].fetch_add(1,Relaxed);
        }
        p
    }
    unsafe fn realloc(&self,p:*mut u8,layout:Layout,size:usize)->*mut u8 {
        let p=unsafe {System.realloc(p,layout,size)};
        if ACTIVE.load(Relaxed)&&!p.is_null(){
            account(4,layout.size());
            COUNTS[6].fetch_add(size as u64,Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self,p:*mut u8,layout:Layout) {
        if ACTIVE.load(Relaxed) {
            account(7,layout.size());
            FREE_SIZE[layout.size().min(512)].fetch_add(1,Relaxed);
        }
        unsafe {System.dealloc(p,layout)};
    }
}
fn reset_counts() {
    debug_assert!(!ACTIVE.load(Relaxed));
    for x in COUNTS.iter().chain(&ALLOC_SIZE).chain(&FREE_SIZE) { x.store(0,Relaxed) }
}
fn hist(v:&[AtomicU64;BINS]) {
    print!("[");
    let mut comma="";
    for (i,x) in v.iter().enumerate() {
        let n=x.load(Relaxed);
        if n!=0 {print!("{comma}[{i},{n}]");comma=","}
    }
    print!("]");
}

#[repr(C)]
struct Timespec { seconds:std::ffi::c_long, nano:std::ffi::c_long }
#[repr(C)]
struct MallInfo { arena:usize, ordblks:usize, smblks:usize, hblks:usize, hblkhd:usize,
                  usmblks:usize, fsmblks:usize, uordblks:usize, fordblks:usize, keepcost:usize }
unsafe extern "C" {
    fn clock_gettime(clock:i32,tp:*mut Timespec)->i32;
    fn mallinfo2()->MallInfo;
    fn malloc_trim(pad:usize)->i32;
    fn open(path:*const std::ffi::c_char,flags:i32,...)->i32;
    fn read(fd:i32,output:*mut u8,n:usize)->isize;
    fn close(fd:i32)->i32;
}
fn cpu_ns()->u64 {
    let mut t=Timespec {seconds:0,nano:0};
    assert_eq!(unsafe {clock_gettime(2,&mut t)},0);
    t.seconds as u64*1_000_000_000+t.nano as u64
}
fn smaps()->(u64,u64,u64) {
    let path=c"/proc/self/smaps_rollup";
    let fd=unsafe {open(path.as_ptr(),0)};
    assert!(fd>=0);
    let mut b=[0u8;8192];
    let mut n=0;
    loop {
        assert!(n<b.len());
        let m=unsafe {read(fd,b[n..].as_mut_ptr(),b.len()-n)};
        assert!(m>=0);
        if m==0 {break}
        n+=m as usize;
    }
    assert_eq!(unsafe {close(fd)},0);
    let get=|tag:&[u8]| -> u64 {
        let mut lines=b[..n].split(|&c|c==b'\n');
        let line=lines.find_map(|x|x.strip_prefix(tag)).unwrap();
        line.iter().copied()
            .skip_while(|b|b.is_ascii_whitespace())
            .take_while(u8::is_ascii_digit)
            .fold(0,|a,b|a*10+(b-b'0') as u64)
    };
    (get(b"Rss:"),get(b"Pss:"),get(b"Anonymous:"))
}
fn phase<R>(name:&str,span:usize,meter:bool,f:impl FnOnce()->R)->R{
    reset_counts();
    let instant=Instant::now();let cpu=cpu_ns();
    ACTIVE.store(meter,Relaxed);
    let r=f();
    ACTIVE.store(false,Relaxed);
    let c=cpu_ns()-cpu;let wall=instant.elapsed().as_nanos();
    let counts:[u64;COUNT_FIELDS]=std::array::from_fn(|i|COUNTS[i].load(Relaxed));
    print!("{{\"type\":\"phase\",\"name\":\"{name}\",\"group_ops\":{span},\"cpu_ns\":{c},\"wall_ns\":{wall}}}");
    // The measured action is complete. A second compact line includes exact
    // Rust layout counters and small-layout histograms outside the armed window.
    println!();
    print!("{{\"type\":\"alloc\",\"name\":\"{name}\",\"counts\":{:?},\"alloc_layout_hist\":",counts);
    hist(&ALLOC_SIZE);
    print!(",\"free_layout_hist\":");
    hist(&FREE_SIZE);
    println!("}}");
    r
}

static CREATED_K:AtomicU64=AtomicU64::new(0);
static CREATED_V:AtomicU64=AtomicU64::new(0);
static DROP_K:AtomicU64=AtomicU64::new(0);
static DROP_V:AtomicU64=AtomicU64::new(0);
trait OwnedBytes { fn owned(b:&[u8])->Self; }
impl OwnedBytes for Vec<u8> {fn owned(b:&[u8])->Self {b.to_vec()}}
#[repr(transparent)]
#[derive(Eq,PartialEq)]
struct TrackedKey(Vec<u8>);
#[repr(transparent)]
struct TrackedValue(Vec<u8>);
impl Hash for TrackedKey {fn hash<H:Hasher>(&self,h:&mut H){self.0.hash(h)}}
impl Borrow<[u8]> for TrackedKey {fn borrow(&self)->&[u8]{ &self.0 }}
impl OwnedBytes for TrackedKey {
    fn owned(b:&[u8])->Self {CREATED_K.fetch_add(1,Relaxed);Self(b.to_vec())}
}
impl OwnedBytes for TrackedValue {
    fn owned(b:&[u8])->Self {CREATED_V.fetch_add(1,Relaxed);Self(b.to_vec())}
}
impl Drop for TrackedKey {fn drop(&mut self){DROP_K.fetch_add(1,Relaxed);}}
impl Drop for TrackedValue {fn drop(&mut self){DROP_V.fetch_add(1,Relaxed);}}

fn sample<K:Eq+Hash,V>(stage:&str,db:Option<&Store<K,V>>){
    let (rows,record_bytes,shard_box_bytes)=db.map(Store::del_lifecycle_shape)
        .unwrap_or(([[0;3];64],0,0));
    let mut totals=[0;3];
    for row in &rows {for i in 0..3 {totals[i]+=row[i];}}
    let m=unsafe {mallinfo2()};
    let (rss,pss,anon)=smaps();
    let ck=CREATED_K.load(Relaxed);let dk=DROP_K.load(Relaxed);
    let cv=CREATED_V.load(Relaxed);let dv=DROP_V.load(Relaxed);
    println!(concat!("{{\"type\":\"sample\",\"stage\":\"{}\",\"resident\":{},\"capacity\":{},",
      "\"tables_allocated_b\":{},\"record_b\":{},\"shard_box_b\":{},\"rss_kib\":{},\"pss_kib\":{},\"anonymous_kib\":{},",
      "\"mallinfo2\":{{\"arena\":{},\"ordblks\":{},\"smblks\":{},\"hblks\":{},\"hblkhd\":{},\"usmblks\":{},",
      "\"fsmblks\":{},\"uordblks\":{},\"fordblks\":{},\"keepcost\":{}}},",
      "\"object_counts\":{{\"created_key\":{},\"dropped_key\":{},\"created_value\":{},\"dropped_value\":{}}},",
      "\"shards\":{:?}}}"),
      stage,totals[0],totals[1],totals[2],record_bytes,shard_box_bytes,rss,pss,anon,
      m.arena,m.ordblks,m.smblks,m.hblks,m.hblkhd,m.usmblks,m.fsmblks,m.uordblks,m.fordblks,m.keepcost,
      ck,dk,cv,dv,rows);
}

fn remove_groups<K:Eq+Hash+Borrow<[u8]>+OwnedBytes,V>(
    db:&Store<K,V>,pair:bool,range:std::ops::Range<usize>
){
    for group in range {
        // Round-robin merge of the original worker-local order.
        let worker=group%WORKERS;
        let iteration=group/WORKERS;
        let first=(worker+iteration*WORKERS)*2;
        let a=key(first);let b=key(first+1);
        if pair {
            assert_eq!(db.remove_many_owned(vec![K::owned(&a),K::owned(&b)]).unwrap(),2);
        } else {
            assert!(db.remove(a.as_slice()).is_some());
            assert!(db.remove(b.as_slice()).is_some());
        }
    }
}
fn run<K:Eq+Hash+Borrow<[u8]>+OwnedBytes,V:OwnedBytes>(pair:bool,policy:&str,meter:bool,witness:bool){
    reset_counts(); // Fault in the same counter pages before any baseline snapshot.
    let mut db=None;
    sample::<K,V>("ready",None);
    phase("new",0,meter,||db=Some(Store::with_shards(0,SHARDS)));
    sample("new",db.as_ref());
    phase("prefill",0,meter,||{
        let db=db.as_ref().unwrap();
        for i in 0..KEYS {
            assert!(db.insert(K::owned(&key(i)),V::owned(&value(i))).is_none());
        }
    });
    sample("prefill",db.as_ref());
    assert_eq!(db.as_ref().unwrap().resident_len(),KEYS);
    phase("warmup",WARM,meter,||remove_groups(db.as_ref().unwrap(),pair,0..WARM));
    sample("warmup",db.as_ref());
    for (idx,label) in ["delete25","delete50","delete75","delete100"].into_iter().enumerate() {
        let low=WARM+idx*(MEASURED/PHASES);
        phase(label,MEASURED/PHASES,meter,||remove_groups(db.as_ref().unwrap(),pair,low..low+MEASURED/PHASES));
        sample(label,db.as_ref());
    }
    let s=db.as_ref().unwrap();
    assert_eq!(s.resident_len(),0);
    if witness {
        let expected_k=KEYS*(if pair {2} else {1});
        assert_eq!(DROP_K.load(Relaxed),expected_k as u64);
        assert_eq!(DROP_V.load(Relaxed),KEYS as u64);
        assert_eq!(DROP_K.load(Relaxed),CREATED_K.load(Relaxed));
        assert_eq!(DROP_V.load(Relaxed),CREATED_V.load(Relaxed));
    }
    phase("oracle",0,meter,||for i in 0..KEYS {
        assert!(s.read(key(i).as_slice(),|v|v.is_none()));
    });
    sample("after_oracle",db.as_ref());
    let action=phase("intervention",0,meter,||match policy {
        "hold"=>0,
        "shrink"=>{db.as_ref().unwrap().shrink_to_fit();0}
        "trim"=>unsafe {malloc_trim(0)},
        "drop"=>{drop(db.take());0}
        "shrink-trim"=>{db.as_ref().unwrap().shrink_to_fit();unsafe {malloc_trim(0)}}
        _=>unreachable!(),
    });
    sample("immediate",db.as_ref());
    std::thread::sleep(Duration::from_millis(200));
    sample("idle200",db.as_ref());
    std::thread::sleep(Duration::from_millis(800));
    sample("idle1000",db.as_ref());
    println!("{{\"type\":\"end\",\"oracle_keys\":{KEYS},\"intervention_status\":{action},\"alive\":true}}");
}

fn main(){
    let mut args=std::env::args();
    let _=args.next();
    let mode=args.next().unwrap();
    if mode=="fixture" {
        let mut out=BufWriter::new(std::io::stdout().lock());
        for i in 0..KEYS {
            out.write_all(&key(i)).unwrap();
            out.write_all(&value(i)).unwrap();
        }
        out.flush().unwrap();
        return;
    }
    let pair=match mode.as_str(){"pair"=>true,"singles"=>false,_=>unreachable!()};
    let policy=args.next().unwrap();
    let channel=args.next().unwrap();
    let meter=matches!(channel.as_str(),"alloc"|"dropcounts");
    let witness=channel=="dropcounts";
    assert!(meter||channel=="timing");
    println!("{{\"type\":\"identity\",\"variant\":\"{mode}\",\"policy\":\"{policy}\",\"channel\":\"{channel}\"}}");
    if witness {run::<TrackedKey,TrackedValue>(pair,&policy,meter,true)}
    else {run::<Vec<u8>,Vec<u8>>(pair,&policy,meter,false)}
}

