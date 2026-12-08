use nazo_state::{Change, EntryRef, PersistentStore, WriteStore};
use std::{env, io, path::Path, time::Instant};

fn num(e: Option<EntryRef<'_, [u8]>>) -> u64 {
    u64::from_le_bytes(e.unwrap().value.try_into().unwrap())
}
fn put(n: u64) -> Change<Vec<u8>> {
    Change::set(n.to_le_bytes().to_vec())
}

fn run<const SYNC: bool>(dir: &Path, ordered: bool, count: usize) -> io::Result<()> {
    drop(WriteStore::open(dir)?);
    let db = PersistentStore::<SYNC>::open_with_shards(dir, 16)?;
    let key_bytes: Vec<_> = (0u64..8).map(u64::to_le_bytes).collect();
    let keys: Vec<_> = key_bytes.iter().map(<[u8; 8]>::as_slice).collect();
    let mut samples = Vec::with_capacity(count);
    let begin = Instant::now();
    for g in 0..count {
        let start = Instant::now();
        if ordered {
            db.ordered_batch(&keys, |b| {
                for i in (0..8).step_by(2) {
                    let n = (g * 8 + i) as u64;
                    b.set(i, put(n))?;
                    b.finish_command()?;
                    let current = num(b.entry(i));
                    assert_eq!(current, n);
                    b.set(i, put(current + 1))?;
                    b.finish_command()?;
                    let previous = num(b.entry(i));
                    assert_eq!(previous, n + 1);
                    b.set(i, put(previous + 1))?;
                    b.set(i + 1, put(previous))?;
                    b.finish_command()?;
                    assert_eq!(num(b.entry(i + 1)), previous);
                    b.set(i + 1, Change::Delete)?;
                    b.finish_command()?;
                }
                Ok(())
            })?;
        } else {
            for i in (0..8).step_by(2) {
                let n = (g * 8 + i) as u64;
                db.put(keys[i], &n.to_le_bytes(), None)?;
                db.update(keys[i], |e| {
                    let current = num(e);
                    assert_eq!(current, n);
                    (put(current + 1), ())
                })?;
                db.transaction([keys[i], keys[i + 1]], |[a, _]| {
                    let previous = num(a);
                    assert_eq!(previous, n + 1);
                    ([put(previous + 1), put(previous)], ())
                })?;
                assert_eq!(
                    db.remove(keys[i + 1])?.as_deref(),
                    Some((n + 1).to_le_bytes().as_slice())
                );
            }
        }
        samples.push(start.elapsed().as_nanos() as f64 / 1000.);
    }
    let elapsed = begin.elapsed().as_secs_f64();
    drop(db);
    let reopened = WriteStore::open(dir)?;
    for i in (0..8).step_by(2) {
        let expected = ((count - 1) * 8 + i + 2) as u64;
        reopened.read(keys[i], |x| {
            assert_eq!(x, Some(expected.to_le_bytes().as_slice()))
        })?;
        reopened.read(keys[i + 1], |x| assert!(x.is_none()))?;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{:.1},{:.1}",
        (count * 16) as f64 / elapsed,
        samples[(count * 99).div_ceil(100) - 1]
    );
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let dir = Path::new(&args[1]);
    let grouped = &args[3] == "ordered";
    let n = args[4].parse().unwrap();
    if args[2] == "sync" {
        run::<true>(dir, grouped, n)
    } else {
        run::<false>(dir, grouped, n)
    }
}
