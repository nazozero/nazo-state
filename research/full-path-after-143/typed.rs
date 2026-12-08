//! Linux release consumer. WAL windows require a fresh, empty directory.
use nazo_state::{ByteStore, Change, Codec, OwnedBytes, PersistentStore, TypedStore};
use std::{env, io, path::Path, sync::{Arc, Barrier}};

struct Block<const N: usize>([u8; N]);

impl<const N: usize> Codec for Block<N> {
    type Encoded<'a> = [u8; N];
    type View<'a> = &'a [u8];
    fn encode(&self) -> io::Result<[u8; N]> { Ok(self.0) }
    fn into_encoded(self) -> io::Result<impl OwnedBytes> { Ok(self.0) }
    fn decode(bytes: &[u8]) -> io::Result<&[u8]> { Ok(bytes) }
}

fn ns(clock: i32) -> u64 {
    unsafe extern "C" { fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32; }
    let mut time = [0; 2];
    assert_eq!(unsafe { clock_gettime(clock, &mut time) }, 0);
    (time[0] * 1_000_000_000 + time[1]) as u64
}

struct Window {
    start: u64,
    end: u64,
    cpu: u64,
    latency: Vec<u64>,
    returned: Vec<u64>,
}

fn measure(threads: usize, count: usize, observed: bool, call: impl Fn(usize, usize) -> u64 + Sync) -> Vec<Window> {
    let barrier = Barrier::new(threads);
    std::thread::scope(|scope| {
        (0..threads).map(|id| {
            let call = &call;
            let barrier = &barrier;
            scope.spawn(move || {
                let stride = if count <= 2048 { 1 } else { 16 };
                let mut latency = Vec::with_capacity(count.div_ceil(stride));
                let mut returned = Vec::with_capacity(if observed { count } else { 0 });
                barrier.wait();
                let start = ns(1);
                let c = ns(3);
                for i in 0..count {
                    let stamp = (i % stride == 0).then(|| ns(1));
                    let v = call(id, i);
                    if let Some(t) = stamp { latency.push(ns(1) - t); }
                    if observed { returned.push(v); }
                }
                Window { start, end: ns(1), cpu: ns(3) - c, latency, returned }
            })
        }).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn report(windows: Vec<Window>, count: usize, wal: usize) {
    let start = windows.iter().map(|w| w.start).min().unwrap();
    let end = windows.iter().map(|w| w.end).max().unwrap();
    let cpu: u64 = windows.iter().map(|w| w.cpu).sum();
    let mut latency: Vec<_> = windows.into_iter().flat_map(|w| w.latency).collect();
    latency.sort_unstable();
    println!("{:.2},{:.2},{},{},{},{},{}", count as f64 * 1e9 / (end-start) as f64,
        cpu as f64 / count as f64, latency[(latency.len()*99).div_ceil(100)-1],
        latency[(latency.len()*999).div_ceil(1000)-1], start, end, wal);
}

// Each durable call must produce its own NZSTATE1 frame. Check the whole payload,
// including every caller's sequence in order, exact key, CRC and absent deadline.
fn check_wal<const N: usize>(dir: &Path, hot: bool, threads: usize, n: usize) -> usize {
    let file = std::fs::read(dir.join("state.wal")).unwrap();
    assert_eq!(&file[..8], b"NZSTATE1");
    let mut rest = &file[8..];
    let mut seq = vec![0; threads];
    while !rest.is_empty() {
        let len = u64::from_le_bytes(rest[..8].try_into().unwrap());
        assert_eq!(!len, u64::from_le_bytes(rest[8..16].try_into().unwrap()));
        let p = &rest[20..20+len as usize];
        assert_eq!(crc32fast::hash(p), u32::from_le_bytes(rest[16..20].try_into().unwrap()));
        assert_eq!(&p[..3], &[1,0,8]);
        let key = u64::from_le_bytes(p[3..11].try_into().unwrap()) as usize;
        let mut size = N;
        let mut at = 11;
        while size >= 128 {
            assert_eq!(p[at], (size as u8 & 127) | 128);
            size >>= 7;
            at += 1;
        }
        assert_eq!(p[at], size as u8);
        let val = &p[at+1..p.len()-1];
        let x = u64::from_le_bytes(val[..8].try_into().unwrap()) as usize;
        assert_eq!(val.len(), N);
        assert!(val[8..].iter().all(|b| *b == 17));
        assert_eq!(p.last(), Some(&0));
        let id = x/n;
        assert_eq!(key, if hot { 0 } else { id });
        assert_eq!(seq[id], x % n);
        seq[id] += 1;
        rest = &rest[20+len as usize..];
    }
    assert_eq!(seq, vec![n; threads]);
    file.len()
}

// Args: mode (memory/write/sync) representation (inline/vec/borrowed) geometry
// (hot/partition) threads calls-per-thread width directory.
fn puts<const N: usize>(args: &[String], threads: usize, count: usize) {
    let api = args[2].as_str();
    let hot = args[3] == "hot";
    let path = Path::new(&args[7]);
    macro_rules! run {
        ($store:expr) => {{
            let store = Arc::new($store);
            let inline = TypedStore::<u64, Block<N>, _>::from_bytes(store.clone());
            let owned = TypedStore::<u64, Vec<u8>, _>::from_bytes(store);
            let windows = measure(threads, count, false, |id,i| {
                let key = if hot {0} else {id as u64};
                let mut b = [17;N];
                b[..8].copy_from_slice(&((id*count + i) as u64).to_le_bytes());
                match api {
                    "inline" => inline.set_owned(&key, Block(b)),
                    "vec" => owned.set_owned(&key, b.to_vec()),
                    "borrowed" => inline.set(&key, &Block(b)),
                    _ => panic!("bad API"),
                }.unwrap();
                0
            });
            let last = (0..if hot {1} else {threads}).map(|key| {
                inline.read(&(key as u64), |v| {
                    let v = v.unwrap();
                    assert_eq!(v.len(), N);
                    assert!(v[8..].iter().all(|b| *b == 17));
                    let x = u64::from_le_bytes(v[..8].try_into().unwrap()) as usize;
                    assert_eq!(x % count, count-1);
                    if !hot { assert_eq!(x/count,key); }
                    x
                }).unwrap()
            }).collect::<Vec<_>>();
            (windows,last)
        }}
    }
    // New Linux Sync stores default to the extent format. Select the ordinary
    // format by creating an empty Write store before opening it in Sync mode.
    if args[1] == "sync" {
        drop(PersistentStore::<false>::open_with_shards(path, 256).unwrap());
    }
    let (windows,last) = match args[1].as_str() {
        "memory" => run!(ByteStore::new(256)),
        "write" => run!(PersistentStore::<false>::open_with_shards(path,256).unwrap()),
        "sync" | "extent" => run!(PersistentStore::<true>::open_with_shards(path,256).unwrap()),
        _ => panic!("bad persistence mode"),
    };
    let mut wal = 0;
    if args[1] != "memory" {
        if args[1] == "extent" {
            use std::io::Read;
            let mut root = std::fs::File::open(path.join("state.wal")).unwrap();
            let mut magic = [0; 8];
            root.read_exact(&mut magic).unwrap();
            assert_eq!(&magic, b"NZHYB257");
            wal = std::fs::read_dir(path).unwrap().map(|entry| {
                let meta = entry.unwrap().metadata().unwrap();
                if meta.is_file() { meta.len() as usize } else { 0 }
            }).sum();
        } else {
            wal = check_wal::<N>(path,hot,threads,count);
        }
        let reopened = PersistentStore::<false>::open_with_shards(path,4).unwrap();
        for (key,x) in last.into_iter().enumerate() {
            reopened.read(&(key as u64).to_le_bytes(), |v| {
                let v = v.unwrap();
                assert_eq!(v.len(),N);
                assert_eq!(&v[..8],&(x as u64).to_le_bytes());
                assert!(v[8..].iter().all(|b| *b == 17));
            }).unwrap();
        }
    }
    report(windows,threads*count,wal);
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let threads: usize = args[4].parse().unwrap();
    let n: usize = args[5].parse().unwrap();
    if args[1] == "counter" {
        let typed = TypedStore::<u64,u64>::from_bytes(Arc::new(ByteStore::new(256)));
        typed.set(&0,&0).unwrap();
        let windows = measure(threads,n,true,|_,_| typed.update(&0, |old| {
            let next = old.unwrap().value.checked_add(1).unwrap();
            Ok((Change::set(next),next))
        }).unwrap());
        let mut results: Vec<_> = windows.iter().flat_map(|w| w.returned.iter().copied()).collect();
        results.sort_unstable();
        assert!(results.iter().copied().eq(1..=(n*threads) as u64));
        report(windows,threads*n,0);
    } else if args[1] == "million" {
        let typed = TypedStore::<u64,u64>::from_bytes(Arc::new(ByteStore::new(256)));
        for k in 0..1<<20 { typed.set(&k,&k).unwrap(); }
        let windows = measure(threads,n,false,|id,i| {
            let mut x = (i+id*n) as u64 + 10;
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
            let k = (x ^ (x >> 31)) & ((1<<20)-1);
            assert_eq!(typed.read(&k, |v| v).unwrap(), Some(k));
            k
        });
        report(windows,threads*n,0);
    } else {
        match args[6].as_str() {
            "8" => puts::<8>(&args,threads,n),
            "16384" => puts::<16384>(&args,threads,n),
            _ => panic!("unsupported width"),
        }
    }
}
