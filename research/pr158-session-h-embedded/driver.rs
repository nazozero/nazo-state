use nazo_state::{ByteStore, native::Native};
use std::{
    hint::black_box,
    sync::Barrier,
    time::{Duration, Instant},
};

fn gate() {
    assert!(std::io::stdin().read_line(&mut String::new()).unwrap() > 0);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [layer, op, n, size, keys, iterations]: &[String; 6] = args[1..].try_into().unwrap();
    let n: usize = n.parse().unwrap();
    let size: usize = size.parse().unwrap();
    let nk: usize = keys.parse().unwrap();
    let count: usize = iterations.parse().unwrap();
    assert!(nk.is_power_of_two() && nk >= 64 && count > 0);
    let (native, op) = (layer == "native", op.as_str());
    assert!(native || layer == "byte");
    let db = ByteStore::new(nazo_state::default_shard_count());
    let sync = Barrier::new(n + 1);
    std::thread::scope(|scope| {
        for id in 0..n {
            let (db, sync) = (&db, &sync);
            scope.spawn(move || {
                let nat = Native::new(db);
                let keys: Vec<_> = (0..nk).map(|i| format!("u{id:03}:key:{i:06}")).collect();
                let vals = [
                    vec![b'x'; size],
                    vec![b'y'; if op == "resize" { size + 1 } else { size }],
                ];
                let deadline = Some(Instant::now() + Duration::from_secs(3600));
                let put = |k: &[u8], v: &[u8]| {
                    if native {
                        nat.set(k, v).unwrap()
                    } else {
                        db.set(k, v)
                    }
                };
                let get = |k: &[u8], v: &[u8]| {
                    let check = |got: Option<&[u8]>| assert_eq!(got, Some(v));
                    if native {
                        nat.read(k, check).unwrap()
                    } else {
                        db.read(k, check)
                    }
                };
                for i in 0..nk {
                    put(
                        keys[(i * 197 + 7) & (nk - 1)].as_bytes(),
                        &vals[usize::from(op == "mix" && i % 5 != 0)],
                    )
                }
                let run = |i: usize| {
                    let key = |p: usize| keys[(p * 197 + 7) & (nk - 1)].as_bytes();
                    let k = black_box(key(i));
                    let cycle = i / nk;
                    let v = black_box(&vals[1 - (cycle & 1)]);
                    match op {
                        "get" => get(k, &vals[0]),
                        "set" | "resize" => put(k, v),
                        "ttl" if !native => db.put(k, v, deadline).unwrap(),
                        "mix" => {
                            let phase = (cycle + (i & (nk - 1)) % 5) % 10;
                            let value = &vals[usize::from(phase < 5)];
                            if phase % 5 == 0 {
                                put(k, value)
                            } else {
                                get(k, value)
                            }
                        }
                        "take" => {
                            let got = if native {
                                nat.getdel(k).unwrap()
                            } else {
                                db.take(k)
                            };
                            assert_eq!(got.as_deref(), Some(vals[0].as_slice()));
                            drop(got);
                            put(k, &vals[0])
                        }
                        "mget" if native => {
                            let ks = std::array::from_fn::<_, 4, _>(|j| key(i * 4 + j));
                            let rows = nat.mget(&ks).unwrap();
                            assert_eq!(rows.len(), 4);
                            for r in rows {
                                assert_eq!(r.as_ref(), Some(&vals[0]))
                            }
                        }
                        _ => panic!(),
                    }
                };
                let warm = if op == "mix" { 10 } else { 2 };
                let mut samples = Vec::with_capacity(count * nk / 64);
                sync.wait();
                sync.wait();
                for i in 0..warm * nk {
                    run(i)
                }
                sync.wait();
                sync.wait();
                for block in 0..count * nk / 64 {
                    let t = Instant::now();
                    for j in 0..64 {
                        run(block * 64 + j)
                    }
                    samples.push(t.elapsed().as_nanos() as u64)
                }
                sync.wait();
                sync.wait();
                samples.sort_unstable();
                let [a, b, c, d] = [500usize, 950, 990, 999]
                    .map(|p| samples[(p * samples.len()).div_ceil(1000) - 1]);
                eprintln!("{a} {b} {c} {d}");
                for i in 0..nk {
                    let value = match op {
                        "set" | "ttl" | "resize" => count % 2,
                        "mix" => usize::from((count - 1 + i % 5) % 10 < 5),
                        _ => 0,
                    };
                    get(keys[(i * 197 + 7) & (nk - 1)].as_bytes(), &vals[value])
                }
            });
        }
        sync.wait();
        println!("pin");
        gate();
        sync.wait();
        sync.wait();
        println!("ready");
        gate();
        let t = Instant::now();
        sync.wait();
        sync.wait();
        println!("{}", t.elapsed().as_nanos());
        gate();
        sync.wait();
    });
}
