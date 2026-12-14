//! Full public operations, exact returned bytes and final state, fixed work.
//! One complete public call is timed per 16 calls; all calls count toward work.
//! The selected position rotates every four batches to cover every key/position.
use nazo_state::{ByteStore, native::Native};
#[cfg(not(native_only))]
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    env, fs,
    io::{self, Write},
    process::Command,
    sync::Barrier,
    thread,
    time::Instant,
};

fn bulk(v: &[u8]) -> Vec<u8> {
    let mut out = format!("${}\r\n", v.len()).into_bytes();
    out.extend_from_slice(v);
    out.extend_from_slice(b"\r\n");
    out
}
fn frame(a: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", a.len()).into_bytes();
    for v in a {
        out.extend(bulk(v));
    }
    out
}
fn gate(message: &str, expected: &str) {
    println!("{message}");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    assert_eq!(line.trim(), expected);
}
fn sched() -> [u64; 2] {
    let s = fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    let mut v = s.split_whitespace().skip(1).map(|n| n.parse().unwrap());
    [v.next().unwrap(), v.next().unwrap()]
}
fn main() {
    let a = env::args().collect::<Vec<_>>();
    let (surface, op) = (a[1].as_str(), a[2].as_str());
    let n: usize = a[3].parse().unwrap();
    let size: usize = a[4].parse().unwrap();
    let batches: usize = a[5].parse().unwrap();
    let cpus = env::var("A_CPUS")
        .unwrap()
        .split(',')
        .map(|n| n.parse::<usize>().unwrap())
        .collect::<Vec<_>>();
    assert!(n > 0 && batches > 0 && n <= cpus.len());
    #[cfg(native_only)]
    assert_eq!(surface, "native");
    #[cfg(not(native_only))]
    assert!(matches!(surface, "commands" | "request"));
    assert!(matches!(op, "get" | "set" | "mget" | "mix" | "varset"));
    let store = ByteStore::new(256);
    #[cfg(not(native_only))]
    let service = EmbeddedCommands::memory(&store);
    let ready = Barrier::new(n + 1);
    let (ready, cpus, store) = (&ready, &cpus, &store);
    #[cfg(not(native_only))]
    let service = &service;
    thread::scope(|scope| {
        let mut threads = Vec::new();
        for t in 0..n {
            threads.push(scope.spawn(move || {
                let path = fs::read_link("/proc/thread-self").unwrap();
                let tid = path.file_name().unwrap().to_str().unwrap();
                assert!(
                    Command::new("taskset")
                        .args(["-pc", &cpus[t].to_string(), tid])
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
                let db = Native::new(store);
                #[cfg(not(native_only))]
                let mut conn = service.connect(RespVersion::Resp2);
                let keys = (0..64)
                    .map(|k| format!("key:{t:04}:{k:07}").into_bytes())
                    .collect::<Vec<_>>();
                let values = (0..2)
                    .map(|g| {
                        let len = size + usize::from(op == "varset" && g == 1);
                        (0..len)
                            .map(|i| (t * 17 + i * 131 + g) as u8)
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                let mut expected = [0usize; 64];
                let replies = values.iter().map(|v| bulk(v)).collect::<Vec<_>>();
                let get = keys
                    .iter()
                    .map(|k| [b"GET".as_slice(), k.as_slice()])
                    .collect::<Vec<_>>();
                let set = values
                    .iter()
                    .map(|v| {
                        keys.iter()
                            .map(|k| [b"SET".as_slice(), k.as_slice(), v.as_slice()])
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                let mk = (0..64)
                    .map(|k| [0, 1, 2, 3].map(|j| keys[(k + j) & 63].as_slice()))
                    .collect::<Vec<_>>();
                let mget = mk
                    .iter()
                    .map(|k| [b"MGET".as_slice(), k[0], k[1], k[2], k[3]])
                    .collect::<Vec<_>>();
                let gf = get.iter().map(|a| frame(a)).collect::<Vec<_>>();
                let sf = set
                    .iter()
                    .map(|v| v.iter().map(|a| frame(a)).collect::<Vec<_>>())
                    .collect::<Vec<_>>();
                let mf = mget.iter().map(|a| frame(a)).collect::<Vec<_>>();
                let mut mr = b"*4\r\n".to_vec();
                for _ in 0..4 {
                    mr.extend_from_slice(&replies[0]);
                }
                for a in &set[0] {
                    #[cfg(native_only)]
                    db.set(a[1], a[2]).unwrap();
                    #[cfg(not(native_only))]
                    assert_eq!(conn.command(a).unwrap(), b"+OK\r\n");
                }
                let mut lat = vec![u64::MAX; batches];
                std::hint::black_box(&lat);
                let writes = match op {
                    "set" | "varset" => 5,
                    "mix" => 1,
                    _ => 0,
                };
                let mut run = |batch: usize, timed: bool| {
                    let mut one = |i: usize| {
                        let k = batch * 16 + i;
                        let ix = (37 * k + 3) & 63;
                        if k % 5 < writes {
                            expected[ix] ^= 1;
                            let g = expected[ix];
                            #[cfg(native_only)]
                            db.set(&keys[ix], &values[g]).unwrap();
                            #[cfg(not(native_only))]
                            assert_eq!(
                                if surface == "request" {
                                    conn.request(&sf[g][ix])
                                } else {
                                    conn.command(&set[g][ix])
                                }
                                .unwrap(),
                                b"+OK\r\n"
                            );
                        } else if op == "mget" {
                            #[cfg(native_only)]
                            {
                                let out = db.mget(&mk[ix]).unwrap();
                                assert_eq!(out.len(), 4);
                                for v in out {
                                    assert_eq!(v.as_deref(), Some(values[0].as_slice()));
                                }
                            }
                            #[cfg(not(native_only))]
                            assert_eq!(
                                if surface == "request" {
                                    conn.request(&mf[ix])
                                } else {
                                    conn.command(&mget[ix])
                                }
                                .unwrap(),
                                mr
                            );
                        } else {
                            #[cfg(native_only)]
                            assert_eq!(
                                db.get(&keys[ix]).unwrap().as_deref(),
                                Some(values[expected[ix]].as_slice())
                            );
                            #[cfg(not(native_only))]
                            assert_eq!(
                                if surface == "request" {
                                    conn.request(&gf[ix])
                                } else {
                                    conn.command(&get[ix])
                                }
                                .unwrap(),
                                replies[expected[ix]]
                            );
                        }
                    };
                    if !timed {
                        for i in 0..16 {
                            one(i);
                        }
                        return 0;
                    }
                    let sample = (batch >> 2) & 15;
                    for i in 0..sample {
                        one(i);
                    }
                    let now = Instant::now();
                    one(sample);
                    let elapsed = now.elapsed().as_nanos() as u64;
                    for i in sample + 1..16 {
                        one(i);
                    }
                    elapsed
                };
                for j in 0..512 {
                    run(j, false);
                }
                ready.wait();
                ready.wait();
                let before = sched();
                for (j, row) in lat.iter_mut().enumerate() {
                    *row = run(j + 512, true);
                }
                let after = sched();
                ready.wait();
                ready.wait();
                for (ix, key) in get.iter().enumerate() {
                    #[cfg(native_only)]
                    assert_eq!(
                        db.get(key[1]).unwrap().as_deref(),
                        Some(values[expected[ix]].as_slice())
                    );
                    #[cfg(not(native_only))]
                    assert_eq!(conn.command(key).unwrap(), replies[expected[ix]]);
                }
                (lat, after[0] - before[0], after[1] - before[1])
            }));
        }
        ready.wait();
        gate("ready", "go");
        let now = Instant::now();
        ready.wait();
        ready.wait();
        gate(&now.elapsed().as_nanos().to_string(), "verify");
        ready.wait();
        let (mut lat, mut wait, mut slices) = (Vec::new(), 0, 0);
        for h in threads {
            let (samples, w, s) = h.join().unwrap();
            lat.extend(samples);
            wait += w;
            slices += s;
        }
        lat.sort_unstable();
        let p = |n: usize| lat[(lat.len() * n).div_ceil(1000) - 1];
        println!(
            "{} {} {} {} {wait} {slices}",
            p(500),
            p(950),
            p(990),
            p(999)
        );
    });
}
