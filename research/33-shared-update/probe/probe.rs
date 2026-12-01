// Per-call sampling uses the copied mutation path only in diagnostic mode.
// Clean and external-sampled calls always enter Store::update.
use nazo_state::{Change, EntryRef, Store};
use std::{fs, hint::black_box, io::{BufWriter, Write}, sync::Barrier, thread, time::Instant};

type Key = [u8; 8];
type Table = Store<Key, i64>;

#[repr(C)]
struct Timespec { sec: i64, nsec: i64 }
unsafe extern "C" {
    fn getrusage(who: i32, out: *mut [i64; 18]) -> i32;
    fn sched_setaffinity(tid: i32, size: usize, mask: *const u64) -> i32;
    fn clock_gettime(id: i32, out: *mut Timespec) -> i32;
}
fn pin(cpu: usize) {
    assert!(cpu < 64);
    assert_eq!(unsafe { sched_setaffinity(0, 8, &(1_u64 << cpu)) }, 0);
}
// Linux x86-64 struct rusage has two timevals followed by fourteen long counters.
fn usage() -> [u64; 3] {
    let mut raw = [0_i64; 18];
    assert_eq!(unsafe { getrusage(1, &mut raw) }, 0);
    let ns = ((raw[0] + raw[2]) * 1_000_000_000 + (raw[1] + raw[3]) * 1000) as u64;
    [ns, raw[16] as u64, raw[17] as u64]
}
fn cpu_ns() -> u64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.sec * 1_000_000_000 + t.nsec) as u64
}
fn memory() -> (u64, u64) {
    let file = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |name: &str| -> u64 { file.lines().find_map(|l| l.strip_prefix(name))
        .unwrap().split_whitespace().next().unwrap().parse().unwrap() };
    (field("Rss:"), field("Pss:"))
}
fn callback<const INC: bool>(v: Option<EntryRef<'_, i64>>) -> (Change<i64>, i64) {
    let old = *v.unwrap().value;
    if INC { (Change::set(old + 1), old + 1) } else { (Change::Keep, old) }
}
#[derive(Default, Clone, Copy)]
struct Sample { pre: u64, acquire: u64, rest: u64, miss: bool }
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
struct Panel<'a> {
    table: &'a Table, keys: [Key; 4], n: usize, rep: usize, cpus: [usize; 4], dir: &'a str,
}
impl Panel<'_> {
    fn run<const INC: bool, const MODE: usize>(&self, owned: bool) {
        let Self { table, keys, n, rep, cpus, dir } = *self;
        let gate = Barrier::new(5);
        let layout = if owned { "owned" } else { "rotate" };
        let op = if INC { "inc" } else { "keep" };
        for k in keys { table.insert(k, 17); }
        let (rows, elapsed, cpu, mem) = thread::scope(|s| {
            let ts: Vec<_> = cpus.iter().enumerate().map(|(lane,&c)| {
                let gate = &gate;
                s.spawn(move || {
                    pin(c);
                    let stream = black_box(std::array::from_fn::<_,4,_>(|i| keys[if owned {lane} else {i}]));
                    let mut samples = vec![Sample::default(); if MODE > 0 { n/64 } else {0}];
                    for v in &mut samples { *black_box(v) = Sample::default(); }
                    let mut positions = Vec::new();
                    if MODE > 0 { positions.extend((0..n/64).map(|b|
                        (mix(0x55aaff ^ ((rep as u64)<<45) ^ ((lane as u64)<<40) ^ b as u64) & 63) as usize)); }
                    for i in 0..4096 { black_box(table.update(stream[i&3], callback::<INC>)); }
                    gate.wait(); gate.wait();
                    let start_usage = usage();
                    let start = Instant::now();
                    let mut sum = 0_u64;
                    for j in 0..n {
                        let k = stream[j & 3];
                        let v = if MODE != 0 && j&63 == positions[j/64] {
                            let t = Instant::now();
                            if MODE == 2 {
                                let (v,b,a,miss) = table.r33_probe(k,callback::<INC>);
                                let end = Instant::now();
                                samples[j/64] = Sample { pre: (b-t).as_nanos() as u64,
                                    acquire:(a-b).as_nanos() as u64, rest:(end-a).as_nanos() as u64, miss };
                                v
                            } else {
                                let v = table.update(k,callback::<INC>);
                                samples[j/64].rest = t.elapsed().as_nanos() as u64;
                                v
                            }
                        } else { table.update(k,callback::<INC>) };
                        sum += v as u64;
                    }
                    let finish = Instant::now();
                    let end_usage = usage();
                    let delta = std::array::from_fn::<_,3,_>(|i| end_usage[i] - start_usage[i]);
                    gate.wait(); gate.wait();
                    (sum,finish,samples,delta,(finish-start).as_nanos() as u64)
                })
            }).collect();
            gate.wait();
            for k in keys { table.insert(k, 17); }
            let mem = memory();
            let c = cpu_ns(); let t = Instant::now();
            gate.wait(); gate.wait();
            let cpu = cpu_ns()-c;
            gate.wait();
            let rows: Vec<_> = ts.into_iter().map(|h| h.join().unwrap()).collect();
            let end = rows.iter().map(|r| r.1).max().unwrap();
            (rows,(end-t).as_nanos() as u64,cpu,mem)
        });
        let expected = 17 + if INC { n as i64 } else {0};
        for k in keys { assert_eq!(table.read(&k, |v| *v.unwrap()),expected); }
        let total = n as u64 * 4;
        assert_eq!(rows.iter().map(|r| r.0).sum::<u64>(), total*17 +
            if INC {2 * n as u64 * (n as u64 + 1)} else {0});
        let resources: [u64;3] = std::array::from_fn(|i| rows.iter().map(|r| r.3[i]).sum());
        let lane_wall: u64 = rows.iter().map(|r|r.4).sum();
        if MODE > 0 {
            let path = format!("{dir}/{rep}-{layout}-{op}-{MODE}.bin");
            let mut f = BufWriter::new(fs::File::create(path).unwrap());
            for (_,_,samples,_,_) in rows {
                for q in samples {
                    for x in [q.pre,q.acquire,q.rest] { f.write_all(&x.to_le_bytes()).unwrap(); }
                    f.write_all(&[u8::from(q.miss)]).unwrap();
                }
            }
            f.flush().unwrap();
        }
        println!("{rep},{layout},{op},{MODE},{total},{elapsed},{cpu},{},{},{},{},{},{},{}",mem.0,mem.1,expected,resources[0],resources[1],resources[2],lane_wall);
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let rep: usize = args[1].parse().unwrap(); let n: usize = args[2].parse().unwrap();
    let cpus: [usize;4] = args[3].split(',').map(|s|s.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
    assert!(n > 0 && n.is_multiple_of(64));
    let table = Table::with_shards(4,256);
    let routes = [17,85,150,229];
    let mut keys = [None;4];
    for i in 0_u64.. {
        let k = i.to_le_bytes();
        let (ix,_,_) = table.r33_address(&k);
        if let Some(j) = routes.iter().position(|v| *v==ix) { keys[j].get_or_insert(k); }
        if keys.iter().all(Option::is_some) {break;}
    }
    let keys = keys.map(Option::unwrap);
    let mut value_lines = std::collections::HashSet::new();
    for (j,k) in keys.iter().enumerate() {table.insert(*k,17); let (ix,lock,v) = table.r33_address(k);
        assert!(v != 0 && ix == routes[j] && value_lines.insert(v/64));
        eprintln!("{rep},{j},{},{ix},{lock},{v}",u64::from_le_bytes(*k));
    }
    let panel = Panel {table:&table, keys, n, rep, cpus, dir:&args[4]};
    // Each of the 12 positions is traversed in both directions across repetitions.
    for pos in 0..12 {
        let cell = ((if rep%2==0 {pos} else {11-pos}) + (rep/2)*5) % 12;
        let owned = cell%2==0;
        match (cell/2%2,cell/4) {
            (0,0) => panel.run::<true,0>(owned), (1,0) => panel.run::<false,0>(owned),
            (0,1) => panel.run::<true,1>(owned), (1,1) => panel.run::<false,1>(owned),
            (0,2) => panel.run::<true,2>(owned), (1,2) => panel.run::<false,2>(owned),
            _ => unreachable!(),
        }
    }
}
