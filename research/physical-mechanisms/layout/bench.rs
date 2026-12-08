mod leaf;
mod quotient;
use leaf::Pages;
use quotient::Quotient;
use std::{
    collections::{BTreeMap, HashMap},
    hint::black_box,
    time::Instant,
};

type Value = Box<[u8]>;
trait Dictionary {
    fn read<T>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> T) -> T;
    fn put(&mut self, k: &[u8], v: Value);
    fn remove(&mut self, k: &[u8]) -> Option<Value>;
    fn storage(&self) -> (usize, usize, usize);
}
impl<const F: bool, const CUT: bool> Dictionary for Pages<F, CUT> {
    fn read<T>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> T) -> T {
        f(self.get(k))
    }
    fn put(&mut self, k: &[u8], v: Value) {
        self.put(k, v)
    }
    fn remove(&mut self, k: &[u8]) -> Option<Value> {
        self.remove(k)
    }
    fn storage(&self) -> (usize, usize, usize) {
        self.key_storage()
    }
}
type Hash = HashMap<Box<[u8]>, Value>;
impl Dictionary for Hash {
    fn read<T>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> T) -> T {
        f(HashMap::get(self, k).map(AsRef::as_ref))
    }
    fn put(&mut self, k: &[u8], v: Value) {
        if let Some(old) = self.get_mut(k) {
            *old = v
        } else {
            self.insert(k.into(), v);
        }
    }
    fn remove(&mut self, k: &[u8]) -> Option<Value> {
        HashMap::remove(self, k)
    }
    fn storage(&self) -> (usize, usize, usize) {
        let n = self.keys().map(|k| k.len()).sum();
        (n, n, 0)
    }
}
#[cfg(main_anchor)]
impl Dictionary for nazo_state::ByteStore {
    fn read<T>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> T) -> T {
        nazo_state::ByteStore::read(self, k, f)
    }
    fn put(&mut self, k: &[u8], v: Value) {
        self.insert_bytes(k, v.into_vec());
    }
    fn remove(&mut self, k: &[u8]) -> Option<Value> {
        nazo_state::ByteStore::remove(self, k).map(Vec::into_boxed_slice)
    }
    fn storage(&self) -> (usize, usize, usize) {
        (0, 0, 0)
    }
}
fn mix(mut n: u64) -> u64 {
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    n ^ (n >> 31)
}
fn key(i: usize, shape: &str) -> Vec<u8> {
    let word = mix(i as u64).to_be_bytes();
    match shape {
        "short" => word.to_vec(),
        "drift" => {
            let tail = 8 + ((i >> 8) % 4) * 8;
            let mut v = Vec::with_capacity(64);
            v.extend_from_slice(&(i as u16 % 256).to_be_bytes());
            v.extend_from_slice(
                &b"/collection/user-profile/object/fields/by-tenant/row::"[..62 - tail],
            );
            for q in 1..tail / 8 {
                v.extend_from_slice(&mix(i as u64 ^ (q as u64 * 991)).to_be_bytes());
            }
            v.extend_from_slice(&word);
            v
        }
        "entropy" => {
            let mut v = Vec::with_capacity(64);
            for j in 1..8 {
                v.extend_from_slice(&mix((i as u64) ^ (j * 991)).to_be_bytes());
            }
            v.extend(word);
            v
        }
        "tenant" => {
            let mut v = Vec::with_capacity(64);
            v.extend_from_slice(&(i as u16 % 256).to_be_bytes());
            v.extend_from_slice(b"/collection/user-profile/object/fields/by-tenant/row::");
            v.extend(word);
            v
        }
        _ => panic!("unknown shape"),
    }
}
fn value(x: usize) -> Value {
    [mix(x as u64).to_ne_bytes(); 3].concat().into_boxed_slice()
}
fn verify<D: Dictionary>(mut d: D) {
    let keys: Vec<Vec<u8>> = (0..900)
        .map(|i| match i % 9 {
            0 => vec![0; i % 200],
            1 => vec![255; i % 99],
            2 => vec![],
            3 => [vec![5; 4096], key(i, "short")].concat(),
            4 => vec![123, 0, i as u8],
            5 => vec![123, 0],
            _ => key(i, "entropy"),
        })
        .collect();
    let mut expected = BTreeMap::<Vec<u8>, Value>::new();
    for i in 0..50000 {
        let x = mix(i + 1);
        let k = &keys[x as usize % keys.len()];
        match (x >> 32) % 3 {
            0 => assert_eq!(expected.remove(k), d.remove(k)),
            1 => {
                let v = if i % 1000 == 0 {
                    vec![41; 524288].into()
                } else {
                    value(i as usize)
                };
                expected.insert(k.clone(), v.clone());
                d.put(k, v);
            }
            _ => d.read(k, |v| assert_eq!(expected.get(k).map(AsRef::as_ref), v)),
        }
        if i % 999 == 0 {
            for k in &keys {
                d.read(k, |v| assert_eq!(expected.get(k).map(AsRef::as_ref), v));
            }
        }
    }
    for k in &keys {
        assert_eq!(expected.remove(k), d.remove(k));
    }
    assert!(keys.iter().all(|k| d.read(k, |v| v.is_none())));
    for k in keys.iter().rev() {
        d.put(k, vec![9].into());
    }
    assert!(keys.iter().all(|k| d.read(k, |v| v == Some(&[9][..]))));
}
fn pss() -> i64 {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    text.lines()
        .find_map(|l| l.strip_prefix("Pss_Anon:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
#[repr(C)]
struct Timespec {
    s: i64,
    ns: i64,
}
unsafe extern "C" {
    fn clock_gettime(id: i32, ts: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut ts = Timespec { s: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut ts) }, 0);
    ts.s as u64 * 1_000_000_000 + ts.ns as u64
}
fn run<D: Dictionary>(mut d: D, shape: &str, mode: &str, n: usize, seed: u64, cap: usize) {
    assert!(n.is_power_of_two());
    let before = pss();
    let ct = cpu();
    let wt = Instant::now();
    for j in 0..n {
        let i = (j.wrapping_mul(15485863).wrapping_add(seed as usize)) & (n - 1);
        d.put(&key(i, shape), value(i));
    }
    let build_ns = wt.elapsed().as_nanos();
    let build_cpu = cpu() - ct;
    let base = pss() - before;
    let (logical, allocated, pages) = d.storage();
    let emit = |phase: &str, ops: usize, wall: u128, cpu_ns: u64, p99: u64, check: u64| {
        println!(
            "{seed},{mode},{shape},{n},{cap},{phase},{ops},{:.2},{:.2},{p99},{base},{logical},{allocated},{pages},{check}",
            wall as f64 / ops as f64,
            cpu_ns as f64 / ops as f64
        );
    };
    emit("build", n, build_ns, build_cpu, 0, 0);
    let keys: Vec<_> = (0..2 * n)
        .map(|i| key(i, shape).into_boxed_slice())
        .collect();
    let count = n.clamp(131072, 524288);
    let trace: Vec<_> = (0..count).map(|j| mix((j as u64) ^ seed)).collect();
    for phase in ["hit", "miss", "mixed", "relocate"] {
        let mut samples = Vec::with_capacity(count / 24);
        let mut checksum = 0u64;
        let ops = if phase == "relocate" {
            n.min(count)
        } else {
            count
        };
        let ct = cpu();
        let wt = Instant::now();
        for (j, x) in trace[..ops].iter().copied().enumerate() {
            let idx = x as usize & (n - 1);
            let sampled = (x >> 48) & 31 == 0;
            let start = sampled.then(Instant::now);
            let observed = match phase {
                "hit" => d.read(&keys[idx], |v| v.unwrap()[0]),
                "miss" => {
                    assert!(d.read(&keys[n + idx], |v| v.is_none()));
                    0
                }
                "mixed" if (x >> 40) % 5 == 0 => {
                    d.put(&keys[idx], value(j));
                    0
                }
                "mixed" => d.read(&keys[idx], |v| v.unwrap()[0]),
                "relocate" => {
                    let id = j.wrapping_mul(15485863).wrapping_add(seed as usize) & (n - 1);
                    let v = d.remove(&keys[id]).unwrap();
                    let byte = v[0];
                    d.put(&keys[n + id], v);
                    byte
                }
                _ => unreachable!(),
            };
            checksum = checksum.wrapping_add(black_box(observed) as u64);
            if let Some(t) = start {
                samples.push(t.elapsed().as_nanos() as u64);
            }
        }
        let wall = wt.elapsed().as_nanos();
        let cpu_ns = cpu() - ct;
        samples.sort_unstable();
        emit(
            phase,
            ops,
            wall,
            cpu_ns,
            samples[(samples.len() * 99 - 1) / 100],
            checksum,
        );
    }
    let ct = cpu();
    let wt = Instant::now();
    drop(d);
    emit("drop", n, wt.elapsed().as_nanos(), cpu() - ct, 0, 0);
}
// An outlier crosses a leaf's retained prefix and then immediately retires.
fn outlier<D: Dictionary>(mut d: D, mode: &str, seed: u64) {
    let prefix = vec![0x80; 131072];
    let before = pss();
    for i in 0..64 {
        let mut k = prefix.clone();
        k.extend_from_slice(&mix(i).to_be_bytes());
        d.put(&k, value(i as usize));
    }
    let p_initial = pss() - before;
    let bytes_initial = d.storage().0;
    let k = [7u8];
    let ct = cpu();
    let wt = Instant::now();
    d.put(&k, value(99));
    let wall = wt.elapsed().as_nanos();
    let proc_cpu = cpu() - ct;
    let p_after = pss() - before;
    let bytes_after = d.storage().0;
    assert_eq!(d.remove(&k).unwrap(), value(99));
    for i in 0..64 {
        let mut k = prefix.clone();
        k.extend_from_slice(&mix(i).to_be_bytes());
        d.read(&k, |v| assert_eq!(v.unwrap(), value(i as usize).as_ref()));
    }
    println!(
        "{seed},{mode},{wall},{proc_cpu},{p_initial},{p_after},{bytes_initial},{bytes_after},{}",
        d.storage().0
    );
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 1 {
        verify(Hash::new());
        #[cfg(main_anchor)]
        verify(nazo_state::ByteStore::default());
        verify(Quotient::<8>::new());
        verify(Quotient::<16>::new());
        for cap in [4, 7, 32, 64] {
            verify(Pages::<true>::new(cap));
            verify(Pages::<false>::new(cap));
            verify(Pages::<true, true>::new(cap));
        }
        println!("reference checks passed");
        return;
    }
    if args[2] == "outlier" {
        let seed = args[3].parse().unwrap();
        match args[1].as_str() {
            "plain" => outlier(Pages::<false>::new(64), "plain", seed),
            "factored" => outlier(Pages::<true>::new(64), "factored", seed),
            "cut" => outlier(Pages::<true, true>::new(64), "cut", seed),
            "q8" => outlier(Quotient::<8>::new(), "q8", seed),
            #[cfg(main_anchor)]
            "main" => outlier(nazo_state::ByteStore::default(), "main", seed),
            _ => panic!("invalid outlier mode"),
        }
        return;
    }
    let n = args[3].parse().unwrap();
    let seed = args[4].parse().unwrap();
    let cap = args[5].parse().unwrap();
    match args[1].as_str() {
        #[cfg(main_anchor)]
        "main" => run(
            nazo_state::ByteStore::default(),
            &args[2],
            "main",
            n,
            seed,
            cap,
        ),
        "cut" => run(Pages::<true, true>::new(cap), &args[2], "cut", n, seed, cap),
        "q8" => run(Quotient::<8>::new(), &args[2], "q8", n, seed, cap),
        "q16" => run(Quotient::<16>::new(), &args[2], "q16", n, seed, cap),
        "hash" => run(Hash::new(), &args[2], "hash", n, seed, cap),
        "plain" => run(Pages::<false>::new(cap), &args[2], "plain", n, seed, cap),
        "factored" => run(Pages::<true>::new(cap), &args[2], "factored", n, seed, cap),
        _ => panic!("invalid mode"),
    }
}
