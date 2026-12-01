use nazo_state::{Change, Store};
use std::{hint::black_box, time::Instant};
#[repr(C)]
struct Timespec {
    sec: i64,
    ns: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, t: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.sec * 1_000_000_000 + t.ns) as u64
}
fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let db = Store::<usize, u64>::with_shards(1024, 16);
    for k in 0..1024 {
        db.insert(k, k as u64);
    }
    let n = if mode == "tx2" {
        5_000_000u64
    } else {
        25_000_000u64
    };
    let first = cpu();
    let start = Instant::now();
    match mode.as_str() {
        "get" => {
            for i in 0..n {
                db.read(&(i as usize % 1024), |v| {
                    black_box(*v.unwrap());
                });
            }
        }
        "update" => {
            for i in 0..n {
                db.update(i as usize % 1024, |v| {
                    (Change::set(*v.unwrap().value + 1), ())
                });
            }
        }
        "tx2" => {
            for i in 0..n {
                let k = i as usize % 512;
                db.transaction([k, k + 512], |[a, b]| {
                    (
                        [
                            Change::set(*a.unwrap().value + 1),
                            Change::set(*b.unwrap().value + 1),
                        ],
                        (),
                    )
                })
                .unwrap();
            }
        }
        _ => panic!("unknown operation"),
    }
    let wall = start.elapsed().as_nanos();
    let used = cpu() - first;
    let total = (0..1024).map(|k| db.read(&k, |v| *v.unwrap())).sum::<u64>();
    assert_eq!(
        total,
        523776
            + n * match mode.as_str() {
                "get" => 0,
                "update" => 1,
                _ => 2,
            }
    );
    println!("{{\"n\":{n},\"wall_ns\":{wall},\"cpu_ns\":{used},\"checksum\":{total}}}");
}
