use nazo_state::{Change, WriteStore};
use std::time::{Duration, Instant};
use std::{env, io};

fn run<const N: usize>(path: &str, mode: &str, iterations: usize) -> io::Result<()> {
    let db = WriteStore::open_with_shards(path, 4)?;
    let keys: [[u8; 1]; N] = std::array::from_fn(|i| [i as u8]);
    let deadline = Instant::now() + Duration::from_secs(3600);
    let mut bulk = vec![0u8; N];
    db.transaction(keys, |_| {
        (std::array::from_fn(|_| Change::set(vec![0])), ())
    })?;
    let start = Instant::now();
    for index in 1..=iterations {
        db.transaction(keys, |old| {
            (
                std::array::from_fn(|i| {
                    let value = old[i].unwrap().value[0];
                    match mode {
                        "keep" => {
                            std::hint::black_box(value);
                            Change::Keep
                        }
                        "permanent" => Change::set(vec![value.wrapping_add(1)]),
                        "mixed" if i == 0 => Change::until(vec![value.wrapping_add(1)], deadline),
                        "mixed" if i == N - 1 => Change::until(vec![index as u8], deadline),
                        "mixed" => Change::set(vec![index as u8]),
                        _ => panic!(),
                    }
                }),
                (),
            )
        })?;
    }
    let wall = start.elapsed().as_nanos();
    if mode != "keep" {
        bulk.fill(iterations as u8);
    }
    drop(db);
    let db = WriteStore::open_with_shards(path, 4)?;
    for (i, key) in keys.iter().enumerate() {
        db.read(key, |v| assert_eq!(v, Some(&bulk[i..=i])))?;
        assert_eq!(
            db.ttl(key)?.flatten().is_some(),
            mode == "mixed" && (i == 0 || i == N - 1)
        );
    }
    println!("{wall}");
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let count = args[4].parse().unwrap();
    if args[3] == "2" {
        run::<2>(&args[1], &args[2], count)
    } else {
        run::<64>(&args[1], &args[2], count)
    }
}
