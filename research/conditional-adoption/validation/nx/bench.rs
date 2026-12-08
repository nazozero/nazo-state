use nazo_state::{Change, PersistentStore};
use std::{hint::black_box, path::Path, sync::Barrier, time::Instant};

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
// Verbatim baseline body (9adddd0), instantiated alongside the actual public
// candidate to keep the randomized map, WAL backend and traces identical.
fn direct<const S: bool>(store: &PersistentStore<S>, key: &[u8], value: Vec<u8>) -> bool {
    store
        .update(key, |entry| {
            if entry.is_none() {
                (
                    Change::Put {
                        value,
                        expires_at: None,
                    },
                    None,
                )
            } else {
                (Change::Keep, Some(value))
            }
        })
        .unwrap()
        .is_none()
}
fn clock() -> u64 {
    #[repr(C)]
    struct TS {
        sec: i64,
        ns: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, t: *mut TS) -> i32;
    }
    let mut t = TS { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.ns as u64
}
fn files(p: &Path) -> u64 {
    if p.is_dir() {
        std::fs::read_dir(p)
            .unwrap()
            .map(|e| files(&e.unwrap().path()))
            .sum()
    } else {
        p.metadata().unwrap().len()
    }
}
fn run<const SYNC: bool>(path: &Path, case: &str, n: usize, seed: u64, rev: bool) {
    let workers = if case.starts_with("single-") { 1 } else { 6 };
    let domain = if case.starts_with("hot") { 1 } else { 4096 };
    let reject = match case {
        "hot" | "spread" | "single-spread" => 100,
        "mixed" | "hot-mixed" => 75,
        "success" | "single-success" => 0,
        _ => panic!("case"),
    };
    if std::env::var_os("NX_ORDINARY").is_some() {
        drop(nazo_state::WriteStore::open_with_shards(path, 64).unwrap());
    }
    let store = PersistentStore::<SYNC>::open_with_shards(path, 64).unwrap();
    let unique: Vec<_> = (0..n)
        .map(|i| ((i + domain) as u64).to_le_bytes())
        .collect();
    let mut requests = Vec::new();
    for i in 0..n {
        let r = mix(i as u64 ^ seed);
        let hit = r % 100 < reject;
        let k = if hit {
            ((r >> 32) % domain as u64).to_le_bytes()
        } else {
            unique[i]
        };
        requests.push((k, hit));
    }
    for keys in (0..domain).collect::<Vec<_>>().chunks(48) {
        store
            .replace_many_owned(
                keys.iter()
                    .map(|&i| ((i as u64).to_le_bytes().to_vec(), vec![8; 24]))
                    .collect(),
            )
            .unwrap();
    }
    let successes = requests.iter().filter(|(_, hit)| !*hit).count();
    let success_keys: Vec<_> = requests
        .iter()
        .filter_map(|(k, hit)| (!*hit).then_some(k.as_slice()))
        .collect();
    // Pre-grow the same key set before either measured mode.
    for chunk in success_keys.chunks(48) {
        store
            .replace_many_owned(chunk.iter().map(|k| (k.to_vec(), vec![9; 24])).collect())
            .unwrap();
    }
    let only_public = std::env::var_os("NX_PUBLIC_ONLY").is_some();
    for probe in [rev, !rev] {
        if only_public && !probe {
            continue;
        }
        for chunk in success_keys.chunks(48) {
            store.remove_many_borrowed(chunk.to_vec()).unwrap();
        }
        let start = Barrier::new(workers + 1);
        let before = files(path);
        let (ns, cpu, lats, ok) = std::thread::scope(|scope| {
            let mut hs = Vec::new();
            for t in 0..workers {
                let (store, start, req) = (&store, &start, &requests);
                hs.push(scope.spawn(move || {
                    let mut lats = Vec::with_capacity(n / workers / 32 + 1);
                    let mut count = 0;
                    start.wait();
                    for i in (t..n).step_by(workers) {
                        let (key, hit) = &req[i];
                        let timing =
                            (n <= 4096 || mix(i as u64 + seed) % 32 == 0).then(Instant::now);
                        let val = black_box(vec![9; 24]);
                        let ok = if probe {
                            store.insert_if_absent(key, val, None).unwrap()
                        } else {
                            direct(store, key, val)
                        };
                        if let Some(t) = timing {
                            lats.push(t.elapsed().as_nanos() as u64);
                        }
                        assert_ne!(ok, *hit);
                        count += usize::from(ok);
                    }
                    (lats, count)
                }));
            }
            let cpu = clock();
            let t = Instant::now();
            start.wait();
            let mut lats = Vec::new();
            let mut applied = 0;
            for h in hs {
                let (mut v, c) = h.join().unwrap();
                lats.append(&mut v);
                applied += c;
            }
            (t.elapsed().as_nanos() as u64, clock() - cpu, lats, applied)
        });
        assert_eq!(ok, successes);
        let mut sorted = lats;
        sorted.sort_unstable();
        let after = files(path);
        for (k, hit) in &requests {
            assert!(
                store
                    .read(k, |v| v == Some(&[if *hit { 8 } else { 9 }; 24]))
                    .unwrap()
            );
        }
        println!(
            "{case},{SYNC},{workers},{probe},{n},{ns},{cpu},{},{},{ok},{}",
            sorted[(sorted.len() * 99).div_ceil(100) - 1],
            sorted.len(),
            after - before
        );
    }
    drop(store);
    let reopened = PersistentStore::<SYNC>::open_with_shards(path, 64).unwrap();
    for (k, hit) in &requests {
        assert!(
            reopened
                .read(k, |v| v == Some(&[if *hit { 8 } else { 9 }; 24]))
                .unwrap()
        );
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let n = a[4].parse().unwrap();
    let seed = a[5].parse().unwrap();
    let rev = a[6] == "1";
    if a[2] == "sync" {
        run::<true>(dir, &a[3], n, seed, rev)
    } else {
        run::<false>(dir, &a[3], n, seed, rev)
    }
}
