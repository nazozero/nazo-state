use nazo_state::ByteStore;
use std::hint::black_box;
use std::{env, fs, time::Instant};

fn tick() -> u64 {
    let text = fs::read_to_string("/proc/self/schedstat").unwrap();
    text.split_whitespace().next().unwrap().parse().unwrap()
}

fn measure(name: &str, body: impl FnOnce() -> u64) {
    let cpu = tick();
    let start = Instant::now();
    let result = black_box(body());
    let elapsed = start.elapsed().as_nanos();
    let cpu = tick() - cpu;
    let smaps = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let pss = smaps.lines().find_map(|s| s.strip_prefix("Pss:")).unwrap();
    println!(
        "{name},{elapsed},{cpu},{},{}",
        pss.split_whitespace().next().unwrap(),
        result
    );
}

fn size(s: &str, i: usize) -> usize {
    match s {
        "uniform" => 8,
        "growth" => 12,
        "mixed" => [8, 12, 28, 40, 64, 512][i % 6],
        "holes" => {
            if i % 2 == 0 {
                8
            } else {
                28
            }
        }
        _ => unreachable!(),
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let scenario = &args[1];
    let n = args[2].parse::<usize>().unwrap();
    assert!(n.is_power_of_two());
    let store = ByteStore::new(256);
    let key = |n: usize| (n as u64).to_le_bytes();
    let route = |i: usize| i.wrapping_mul(2654435761) & (n - 1);
    let mut value = [0u8; 512];
    measure("fill", || {
        for i in 0..n {
            let i = route(i);
            let len = if scenario == "growth" {
                8
            } else {
                size(scenario, i)
            };
            value[0] = i as u8;
            value[len - 1] = !value[0];
            store.set(&key(i), &value[..len]);
        }
        n as u64
    });
    if scenario == "growth" {
        measure("grow", || {
            for i in 0..n {
                let i = route(i);
                value[0] = i as u8;
                value[11] = !value[0];
                store.set(&key(i), &value[..12]);
            }
            n as u64
        });
    }
    let kept = |i: usize| scenario != "holes" || i % 2 == 0 || i % 128 == 1;
    if scenario == "holes" {
        measure("release-63-of-64-wide", || {
            let mut count = 0;
            for i in 0..n {
                let i = route(i);
                if !kept(i) {
                    assert!(store.delete(&key(i)).unwrap());
                    count += 1;
                }
            }
            count
        });
    }
    for (name, missing) in [("read", false), ("miss", true)] {
        measure(name, || {
            let mut sum = 0;
            for i in 0..n {
                let i = route(i);
                let present = !missing && kept(i);
                let result = store.read(&key(if missing { i + n } else { i }), |v| {
                    v.map(|bytes| (bytes.len(), bytes[0], bytes[bytes.len() - 1]))
                });
                if present {
                    let (len, head, tail) = result.unwrap();
                    assert_eq!((len, head, tail), (size(scenario, i), i as u8, !(i as u8)));
                    sum += len as u64;
                } else {
                    assert!(result.is_none());
                }
            }
            sum
        });
    }
    if scenario == "holes" {
        measure("refill", || {
            let mut count = 0;
            for i in 0..n {
                let i = route(i);
                if !kept(i) {
                    value[0] = i as u8;
                    value[27] = !value[0];
                    store.set(&key(i), &value[..28]);
                    count += 1;
                }
            }
            count
        });
        measure("verify-refill", || {
            let mut sum = 0;
            for i in 0..n {
                let i = route(i);
                store.read(&key(i), |v| {
                    let b = v.unwrap();
                    assert_eq!(
                        (b.len(), b[0], b[b.len() - 1]),
                        (size(scenario, i), i as u8, !(i as u8))
                    );
                    sum += b.len() as u64;
                });
            }
            sum
        });
    }
}
