//! Compare field widths across the inline rollback boundary on Linux x86-64.
use nazo_state::{ByteStore, TypedStore};
use std::{env, hint::black_box, io, sync::Arc, time::Instant};

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
unsafe extern "C" {
    fn clock_gettime(id: i32, time: *mut Timespec) -> i32;
}

fn cpu_ns() -> u64 {
    let mut value = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut value) }, 0);
    (value.sec * 1_000_000_000 + value.nsec) as u64
}

fn run<const N: usize>(reject: bool) -> io::Result<()> {
    let data = TypedStore::<u64, Vec<u8>>::from_bytes(Arc::new(ByteStore::new(16)));
    let mut expected = [0u8; 64];
    let mut samples = Vec::new();
    for k in 0..64u64 {
        data.set_owned(&k, vec![0; 4096])?;
    }
    let count = 1_048_576;
    let cpu = cpu_ns();
    let start = Instant::now();
    for i in 0..count {
        let sample = i % 256 == 0;
        let start = sample.then(Instant::now);
        let k = black_box(17 * i % 64);
        let refuse = reject && (i / 64 + k) % 16 == 0;
        let r = data.update_field::<N>(&(k as u64), 13, |field| {
            field[0] = field[0].wrapping_add(1);
            field[N - 1] = field[N - 1].wrapping_sub(1);
            if refuse {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        });
        if refuse {
            assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Interrupted);
        } else {
            assert!(r?);
            expected[k] = expected[k].wrapping_add(1);
        }
        if let Some(t) = start {
            samples.push(t.elapsed().as_nanos());
        }
    }
    let elapsed = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu;
    samples.sort_unstable();
    for (k, &counter) in expected.iter().enumerate() {
        data.read(&(k as u64), |value| {
            let value = value.unwrap();
            for (i, &b) in value.iter().enumerate() {
                assert_eq!(
                    b,
                    if i == 13 {
                        counter
                    } else if i == 12 + N {
                        0u8.wrapping_sub(counter)
                    } else {
                        0
                    }
                );
            }
        })?;
    }
    println!(
        "{count},{elapsed},{cpu},{}",
        samples[(samples.len() * 99).div_ceil(100) - 1]
    );
    Ok(())
}
fn main() -> io::Result<()> {
    let a: Vec<_> = env::args().collect();
    let reject = a[2] == "reject";
    match a[1].as_str() {
        "8" => run::<8>(reject),
        "32" => run::<32>(reject),
        "33" => run::<33>(reject),
        "512" => run::<512>(reject),
        _ => unreachable!(),
    }
}
