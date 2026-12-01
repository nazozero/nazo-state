use nazo_state::{Change, Store};
#[cfg(alloc_probe)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::{hint::black_box, io::{self, Write}, sync::atomic::{AtomicU64, Ordering}, time::Instant};

type Db = Store<usize, u64>;
const KEYS: usize = 1024;

#[cfg(alloc_probe)]
struct Count;
#[cfg(alloc_probe)]
#[global_allocator]
static GLOBAL: Count = Count;
static ALLOC: AtomicU64 = AtomicU64::new(0);
static REALLOC: AtomicU64 = AtomicU64::new(0);
static FREE: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
#[cfg(alloc_probe)]
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        FREE.fetch_add(1, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        REALLOC.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(n as u64, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
fn counts() -> [u64; 4] {
    [&ALLOC,&REALLOC,&FREE,&BYTES].map(|p| p.load(Ordering::Relaxed))
}
#[repr(C)]
struct Ts { sec: i64, ns: i64 }
unsafe extern "C" { fn clock_gettime(id: i32, ts: *mut Ts) -> i32; }
fn cpu() -> u64 {
    let mut ts = Ts { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut ts) }, 0);
    (ts.sec*1_000_000_000 + ts.ns) as u64
}

#[derive(Copy,Clone,Debug,PartialEq)]
enum Op { Get, Update, Tx2, Replace, Delete }

fn value(generation: usize, k: usize) -> u64 {
    ((generation as u64) << 32) | k as u64
}
fn fill(db: &Db) {
    for k in 0..KEYS { db.insert(k, k as u64); }
}
fn callback_update(db: &Db, k: usize) -> u64 {
    db.update(k, |entry| {
        let next = *entry.unwrap().value + 1;
        (Change::set(next), next)
    })
}

fn replace_fixed<const N: usize>(db: &Db, at: usize, generation: usize) {
    let keys: [usize;N] = std::array::from_fn(|j| at + j);
    db.transaction(keys, |_| (keys.map(|k| Change::set(value(generation,k))), ())).unwrap()
}
fn delete_fixed<const N: usize>(db: &Db, at: usize) -> u64 {
    let keys: [usize;N] = std::array::from_fn(|j| at + j);
    db.transaction(keys, |before| {
        let count = before.iter().filter(|x| x.is_some()).count();
        (std::array::from_fn(|_| Change::Delete), count as u64)
    }).unwrap()
}
fn batch_static(db: &Db, op: Op, n: usize, at: usize, generation: usize) -> u64 {
    if op == Op::Replace {
        match n { 1 => replace_fixed::<1>(db, at, generation), 2 => replace_fixed::<2>(db, at, generation),
                  64 => replace_fixed::<64>(db, at, generation), _ => unreachable!() }
        0
    } else {
        match n { 1 => delete_fixed::<1>(db,at), 2 => delete_fixed::<2>(db,at),
                  64 => delete_fixed::<64>(db,at), _ => unreachable!() }
    }
}
fn batch_dynamic(db: &Db, op: Op, n: usize, at: usize, generation: usize) -> u64 {
    if op == Op::Replace {
        let pairs: Vec<_> = (at..at+n).map(|k| (k,value(generation,k))).collect();
        db.replace_many_owned(pairs).unwrap();
        0
    } else {
        let keys: Vec<_> = (at..at+n).collect();
        db.remove_many_owned(keys).unwrap() as u64
    }
}
fn apply(db: &Db, op: Op, n: usize, at: usize, generation: usize, dynamic: bool) -> u64 {
    match op {
        Op::Get => db.read(&at, |v| black_box(*v.unwrap())),
        Op::Update => callback_update(db, at),
        Op::Tx2 => db.transaction([at,at+1], |[a,b]| {
            let x = *a.unwrap().value + 1;
            let y = *b.unwrap().value + 1;
            ([Change::set(x),Change::set(y)], x+y)
        }).unwrap(),
        Op::Replace | Op::Delete => {
            if dynamic { batch_dynamic(db,op,n,at,generation) } else { batch_static(db,op,n,at,generation) }
        }
    }
}

#[derive(Default)]
struct Output {
    cpu_ns:u64, wall_ns:u64, checksum:u64, allocations:[u64;4], samples:Vec<u64>,
}
fn phase(db:&Db, op:Op, arity:usize, operations:usize, timed:bool, sample:bool, dynamic:bool) -> Output {
    let per_epoch = KEYS/arity;
    assert_eq!(operations % per_epoch, 0);
    let mut out = Output::default();
    if sample {out.samples.reserve_exact(operations);}
    for epoch in 0..operations/per_epoch {
        if op == Op::Delete && epoch != 0 {fill(db);}
        let mut folded = 0;
        let wall = Instant::now();
        let c = cpu();
        let a = if cfg!(alloc_probe) { counts() } else { [0;4] };
        for group in 0..per_epoch {
            let at = group*arity;
            if sample {
                let t = Instant::now();
                let result = apply(db,op,arity,at,epoch+1,dynamic);
                out.samples.push(t.elapsed().as_nanos() as u64);
                folded += result;
            } else {
                folded += apply(db,op,arity,at,epoch+1,dynamic);
            }
        }
        let b = if cfg!(alloc_probe) { counts() } else { [0;4] };
        let c_end = cpu();
        let elapsed = wall.elapsed().as_nanos() as u64;
        out.wall_ns += elapsed;
        out.cpu_ns += c_end - c;
        for i in 0..4 {out.allocations[i] += b[i]-a[i];}
        out.checksum += folded;
        if op == Op::Delete {assert_eq!(folded, KEYS as u64);}
    }
    if timed {
        let generations=operations/per_epoch;
        let mut calculated=0u64;
        for k in 0..KEYS {
            let expect=match op {
                Op::Get => Some(k as u64),
                Op::Update | Op::Tx2 => Some(k as u64 + generations as u64),
                Op::Replace => Some(value(generations,k)),
                Op::Delete => None,
            };
            assert_eq!(db.read(&k, |v| v.copied()),expect);
            if let Some(v)=expect {calculated=calculated.wrapping_add(v);}
        }
        black_box(calculated);
    }
    out
}
fn barrier(tag:&str) {
    println!("{tag}"); io::stdout().flush().unwrap();
    let mut line=String::new();
    assert!(io::stdin().read_line(&mut line).unwrap()>0);
    assert_eq!(line.trim(),"continue");
}
fn main() {
    let args:Vec<_>=std::env::args().collect();
    let op=match args[1].as_str() {
        "get"=>Op::Get, "update"=>Op::Update, "tx2"=>Op::Tx2,
        "replace"=>Op::Replace, "delete"=>Op::Delete, _=>panic!("invalid workload"),
    };
    let arity=args[2].parse::<usize>().unwrap();
    let n=args[3].parse::<usize>().unwrap();
    let observer=args[4].as_str();
    let dynamic=match args[5].as_str() { "dynamic"=>true, "static"=>false, _=>panic!("choose static or dynamic") };
    let sample=observer=="latency";
    assert_eq!(cfg!(alloc_probe),observer=="allocation");
    let db=Db::with_shards(KEYS,16);
    fill(&db);
    phase(&db,op,arity,4096,false,false,dynamic);
    fill(&db);
    barrier("ready");
    let mut results=phase(&db,op,arity,n,true,sample,dynamic);
    barrier("done");
    results.samples.sort_unstable();
    let mut bins=Vec::new();
    for value in results.samples {
        if let Some((last,count))=bins.last_mut() && *last==value { *count+=1usize; continue;}
        bins.push((value,1usize));
    }
    print!("{{\"n\":{n},\"arity\":{arity},\"cpu_ns\":{},\"wall_ns\":{},\"checksum\":{},\"oracle_keys\":{KEYS},\"allocations\":{:?},\"bins\":[",
           results.cpu_ns,results.wall_ns,results.checksum,results.allocations);
    for (i,(ns,count)) in bins.iter().enumerate() { if i>0 {print!(",");} print!("[{ns},{count}]"); }
    println!("]}}");
}
