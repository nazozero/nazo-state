mod pages;
use nazo_state::ByteStore;
use pages::Pages;
use std::{
    borrow::Cow,
    env, fs,
    hint::black_box,
    time::{Duration, Instant},
};

trait Points {
    fn put(&self, k: &[u8], v: &[u8], at: Option<Instant>);
    fn read<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R;
    fn take(&self, k: &[u8]) -> Option<Vec<u8>>;
}
impl Points for Pages {
    fn put(&self, k: &[u8], v: &[u8], t: Option<Instant>) {
        self.put(k, Cow::Borrowed(v), t);
    }
    fn read<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.read(k, f)
    }
    fn take(&self, k: &[u8]) -> Option<Vec<u8>> {
        self.take(k)
    }
}
impl Points for ByteStore {
    fn put(&self, k: &[u8], v: &[u8], t: Option<Instant>) {
        self.put(k, v, t).unwrap();
    }
    fn read<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.read(k, f)
    }
    fn take(&self, k: &[u8]) -> Option<Vec<u8>> {
        self.take(k)
    }
}

fn metric() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn cpu() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn mix(mut k: u64) -> u64 {
    k ^= k >> 30;
    k = k.wrapping_mul(0xbf58476d1ce4e5b9);
    k ^= k >> 27;
    k = k.wrapping_mul(0x94d049bb133111eb);
    k ^ (k >> 31)
}
fn phase(label: &str, n: usize, start_pss: u64, mut run: impl FnMut(usize)) {
    let mut samples = Vec::new();
    let c = cpu();
    let t = Instant::now();
    for i in 0..n {
        if i % 128 == 0 {
            let s = Instant::now();
            run(i);
            samples.push(s.elapsed().as_nanos());
        } else {
            run(i);
        }
    }
    let elapsed = t.elapsed().as_nanos();
    let used = cpu() - c;
    samples.sort_unstable();
    println!(
        "{label},{n},{elapsed},{used},{},{},{}",
        metric() as i64 - start_pss as i64,
        samples[(samples.len() * 99).div_ceil(100) - 1],
        samples.len()
    );
}
fn test(db: impl Points, pattern: &str, n: usize) {
    let before = metric();
    let key = |i: usize| {
        let k = match pattern {
            "sparse" => mix(i as u64),
            "boundary" => ((i / 32) * 256 + (i % 32)) as u64,
            _ => i as u64,
        };
        let mut a = [0xab; 14];
        a[..8].copy_from_slice(&k.to_le_bytes());
        a
    };
    let width = if pattern == "other-key" { 14 } else { 8 };
    let len = |i: usize, changed: bool| match pattern {
        "mixed" => [8, 8, 8, 12, 24, 64, 512][i % 7],
        "widen" if changed => [8, 12, 16, 24][i % 4],
        _ => 8,
    };
    let mut bytes = [0u8; 512];
    let at = Instant::now() + Duration::from_secs(3600);
    let perm = |i: usize| i.wrapping_mul(2654435761) & (n - 1);
    phase("fill", n, before, |j| {
        let i = perm(j);
        bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
        db.put(
            &key(i)[..width],
            &bytes[..len(i, false)],
            (pattern == "ttl" && i % 8 == 0).then_some(at),
        );
    });
    phase("rewrite", n, before, |j| {
        let i = perm(j);
        bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
        db.put(
            &key(i)[..width],
            &bytes[..len(i, true)],
            (pattern == "ttl" && i % 8 == 0).then_some(at),
        );
    });
    phase("hit", n * 4, before, |j| {
        let i = perm(j);
        db.read(&key(i)[..width], |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), len(i, true));
            assert_eq!(v[..8], (i as u64).to_le_bytes());
            black_box(v);
        });
    });
    phase("remove_7_of_8", n, before, |j| {
        let i = perm(j);
        if i % 8 != 0 {
            let v = db.take(&key(i)[..width]).unwrap();
            assert_eq!(v[..8], (i as u64).to_le_bytes());
            black_box(v);
        }
    });
    phase("revisit", n, before, |j| {
        let i = perm(j);
        assert_eq!(db.read(&key(i)[..width], |v| v.is_some()), i % 8 == 0);
    });
}
fn control() {
    let db = Pages::new(4);
    let old = Instant::now() - Duration::from_secs(1);
    for k in 0..256u64 {
        db.put(&k.to_le_bytes(), Cow::Owned(k.to_le_bytes().to_vec()), None);
    }
    for k in 0..256u64 {
        let v = vec![k as u8; 4096];
        let ptr = v.as_ptr() as usize;
        db.put(&k.to_le_bytes(), Cow::Owned(v), None);
        assert_eq!(
            db.read(&k.to_le_bytes(), |v| v.unwrap().as_ptr() as usize),
            ptr
        );
        db.put(&k.to_le_bytes(), Cow::Borrowed(&[1; 8]), Some(old));
        assert!(!db.read(&k.to_le_bytes(), |v| v.is_some()));
        assert!(db.take(&k.to_le_bytes()).is_none());
    }
    db.put(b"", Cow::Borrowed(b""), None);
    assert_eq!(db.take(b""), Some(vec![]));
}
fn main() {
    let args: Vec<_> = env::args().collect();
    if args[1] == "control" {
        control();
        return;
    }
    let n: usize = args[3].parse().unwrap();
    if args[1] == "page" {
        test(Pages::new(256), &args[2], n);
    } else {
        test(ByteStore::new(256), &args[2], n);
    }
}
