use nazo_state::{Change, PersistentStore, WriteStore};
use std::{
    io,
    path::Path,
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

fn direct<const S: bool>(
    s: &PersistentStore<S>,
    t: &[u8],
    r: &[u8],
    f: impl FnOnce(&[u8]) -> Vec<u8>,
) -> io::Result<bool> {
    s.transaction([t, r], |[token, receipt]| match (token, receipt) {
        (Some(v), None) => ([Change::Delete, Change::set(f(v.value))], true),
        _ => ([Change::Keep, Change::Keep], false),
    })
}
fn apply<const S: bool>(
    s: &PersistentStore<S>,
    opt: bool,
    t: &[u8],
    r: &[u8],
    f: impl FnOnce(&[u8]) -> Vec<u8>,
) -> io::Result<bool> {
    if opt {
        redeem::consume_once(s, t, r, f)
    } else {
        direct(s, t, r, f)
    }
}
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn key(kind: u8, i: usize) -> [u8; 16] {
    let mut k = [kind; 16];
    k[8..].copy_from_slice(&mix(i as u64).to_be_bytes());
    k
}
fn payload(i: usize) -> [u8; 16] {
    key(0x27, i)
}
fn receipt(v: &[u8]) -> Vec<u8> {
    let mut r = v.to_vec();
    r[0] ^= 0xc3;
    r
}
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Fresh,
    Replay,
    Occupied,
    Read,
}
struct Req {
    kind: Row,
    id: usize,
    t: [u8; 16],
    r: [u8; 16],
}
fn trace(case: &str, n: usize, seed: u64) -> Vec<Req> {
    (0..n)
        .map(|i| {
            let x = mix(i as u64 ^ seed);
            let kind = match case {
                "success" | "single-success" => Row::Fresh,
                "75-replay" | "single-75" | "hot-75" => {
                    if x % 4 == 0 {
                        Row::Fresh
                    } else {
                        Row::Replay
                    }
                }
                "all-replay" => Row::Replay,
                "75-occupied" => {
                    if x % 4 == 0 {
                        Row::Fresh
                    } else {
                        Row::Occupied
                    }
                }
                "read" => Row::Read,
                "mix-read" => {
                    if x % 5 != 0 {
                        Row::Read
                    } else if (x >> 32) % 4 == 0 {
                        Row::Fresh
                    } else {
                        Row::Replay
                    }
                }
                _ => panic!("bad case"),
            };
            let id = if case == "hot-75" && kind == Row::Replay {
                n
            } else {
                i
            };
            Req {
                kind,
                id,
                t: key(b't', id),
                r: key(b'r', id),
            }
        })
        .collect()
}
fn reset(s: &WriteStore, req: &[Req]) {
    for chunk in req.chunks(24) {
        let dels = chunk
            .iter()
            .flat_map(|q| [q.t.as_slice(), q.r.as_slice()])
            .collect();
        s.remove_many_borrowed(dels).unwrap();
        let mut puts = Vec::new();
        for q in chunk {
            if q.kind != Row::Replay {
                puts.push((q.t.to_vec(), payload(q.id).to_vec()))
            }
            if q.kind == Row::Replay || q.kind == Row::Occupied {
                puts.push((q.r.to_vec(), receipt(&payload(q.id))))
            }
        }
        if !puts.is_empty() {
            s.replace_many_owned(puts).unwrap();
        }
    }
}
fn verify_trace(s: &WriteStore, req: &[Req]) {
    for q in req {
        s.read_many_dyn(&[&q.t, &q.r], |x| {
            let live = matches!(q.kind, Row::Occupied | Row::Read);
            assert_eq!(x[0], live.then_some(payload(q.id).as_slice()));
            let r = receipt(&payload(q.id));
            assert_eq!(x[1], (q.kind != Row::Read).then_some(r.as_slice()));
        })
        .unwrap()
    }
}
#[cfg(target_os = "linux")]
fn cpu() -> u64 {
    #[repr(C)]
    struct Time {
        i: i64,
        n: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, t: *mut Time) -> i32;
    }
    let mut t = Time { i: 0, n: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.i as u64 * 1_000_000_000 + t.n as u64
}
#[cfg(not(target_os = "linux"))]
fn cpu() -> u64 {
    0
}
fn phase(
    s: &WriteStore,
    req: &[Req],
    path: &Path,
    opt: bool,
    workers: usize,
    round: usize,
    case: &str,
) {
    reset(s, req);
    let file = path.join("state.wal");
    let start_len = file.metadata().unwrap().len();
    let ready = Barrier::new(workers + 1);
    let release = Barrier::new(workers + 1);
    let (ns, cpu_time, mut samples, success, callbacks) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let ready = &ready;
                let release = &release;
                scope.spawn(move || {
                    let mut samples = Vec::with_capacity(req.len() / workers / 16 + 10);
                    let mut success = 0usize;
                    let mut calls = 0usize;
                    ready.wait();
                    release.wait();
                    for i in (w..req.len()).step_by(workers) {
                        let q = &req[i];
                        let sample = mix(i as u64 ^ 0x90aef) & 15 == 0;
                        let t = sample.then(Instant::now);
                        if q.kind == Row::Read {
                            s.read(&q.t, |v| assert_eq!(v.unwrap(), payload(q.id)))
                                .unwrap();
                        } else {
                            let ok = apply(s, opt, &q.t, &q.r, |bytes| {
                                calls += 1;
                                receipt(bytes)
                            })
                            .unwrap();
                            assert_eq!(ok, q.kind == Row::Fresh);
                            success += ok as usize;
                        }
                        if let Some(t) = t {
                            samples.push(t.elapsed().as_nanos() as u64)
                        }
                    }
                    (samples, success, calls)
                })
            })
            .collect();
        ready.wait();
        let c = cpu();
        let start = Instant::now();
        release.wait();
        let mut samples = vec![];
        let mut ok = 0;
        let mut calls = 0;
        for h in handles {
            let (mut ss, y, z) = h.join().unwrap();
            samples.append(&mut ss);
            ok += y;
            calls += z
        }
        (start.elapsed().as_nanos(), cpu() - c, samples, ok, calls)
    });
    let wal = file.metadata().unwrap().len() - start_len;
    assert_eq!(callbacks, success);
    assert_eq!(success, req.iter().filter(|q| q.kind == Row::Fresh).count());
    verify_trace(s, req);
    samples.sort_unstable();
    let p99 = samples[(99 * samples.len() - 1) / 100];
    println!(
        "{round},{case},{workers},{},{},{},{},{},{p99},{success},{callbacks},{wal}",
        if opt { "probe" } else { "direct" },
        req.len(),
        samples.len(),
        ns,
        cpu_time
    );
}
fn correctness<const S: bool>(dir: &Path, opt: bool) {
    let s = PersistentStore::<S>::open_with_shards(dir, 8).unwrap();
    for initial in [false, true] {
        if initial {
            s.put(b"duplicate", b"token", None).unwrap()
        }
        let e = apply(&s, opt, b"duplicate", b"duplicate", |_| {
            panic!("duplicate callback")
        })
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }
    s.put(
        b"expired-token",
        b"old",
        Some(Instant::now() - Duration::from_millis(1)),
    )
    .unwrap();
    assert!(
        !apply(&s, opt, b"expired-token", b"r", |_| panic!(
            "expired token callback"
        ))
        .unwrap()
    );
    s.put(b"live-token", b"source", None).unwrap();
    s.put(
        b"old-receipt",
        b"old",
        Some(Instant::now() - Duration::from_millis(1)),
    )
    .unwrap();
    assert!(apply(&s, opt, b"live-token", b"old-receipt", |v| v.to_vec()).unwrap());
    s.put(b"protected-token", b"live", None).unwrap();
    s.put(b"protected-receipt", b"original", None).unwrap();
    assert!(
        !apply(
            &s,
            opt,
            b"protected-token",
            b"protected-receipt",
            |_| panic!("occupied callback")
        )
        .unwrap()
    );
    s.read_many_dyn(
        &[
            b"protected-token".as_slice(),
            b"protected-receipt".as_slice(),
        ],
        |v| assert_eq!(v, &[Some(&b"live"[..]), Some(&b"original"[..])]),
    )
    .unwrap();
    for i in 0..48 {
        let t = key(b'x', i);
        let r = key(b'y', i);
        let src = payload(i);
        s.put(&t, &src, None).unwrap();
        let gate = Barrier::new(6);
        let callbacks = AtomicUsize::new(0);
        let ok = std::thread::scope(|sc| {
            let mut th = vec![];
            for _ in 0..4 {
                th.push(sc.spawn(|| {
                    gate.wait();
                    apply(&s, opt, &t, &r, |v| {
                        callbacks.fetch_add(1, Ordering::Relaxed);
                        receipt(v)
                    })
                    .unwrap()
                }));
            }
            let watch = sc.spawn(|| {
                gate.wait();
                for _ in 0..12 {
                    s.read_many_dyn(&[&t, &r], |v| assert_ne!(v[0].is_some(), v[1].is_some()))
                        .unwrap();
                }
            });
            gate.wait();
            watch.join().unwrap();
            th.into_iter()
                .map(|h| h.join().unwrap() as usize)
                .sum::<usize>()
        });
        assert_eq!(ok, 1);
        assert_eq!(callbacks.load(Ordering::Relaxed), 1);
        // A now-missing source must preserve the existing receipt.
        assert!(!apply(&s, opt, &t, &r, |_| panic!("duplicate redemption callback")).unwrap());
    }
    drop(s);
    let reopened = PersistentStore::<S>::open_with_shards(dir, 8).unwrap();
    for i in 0..48 {
        reopened
            .read_many_dyn(&[&key(b'x', i), &key(b'y', i)], |v| {
                assert_eq!(v[0], None);
                assert_eq!(v[1], Some(receipt(&payload(i)).as_slice()));
            })
            .unwrap();
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let case = &a[2];
    if case == "check" {
        let opt = &a[3] == "probe";
        if &a[4] == "sync" {
            correctness::<true>(dir, opt)
        } else {
            correctness::<false>(dir, opt)
        }
        return;
    }
    let w: usize = a[3].parse().unwrap();
    let n: usize = a[4].parse().unwrap();
    let round: usize = a[5].parse().unwrap();
    let requests = trace(case, n, mix(round as u64 + 11));
    let store = WriteStore::open_with_shards(dir, 64).unwrap();
    for mode in if round % 2 == 0 {
        [false, true]
    } else {
        [true, false]
    } {
        phase(&store, &requests, dir, mode, w, round, case)
    }
    drop(store);
    let recovered = WriteStore::open_with_shards(dir, 64).unwrap();
    verify_trace(&recovered, &requests);
}
