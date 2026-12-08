use nazo_state::{Change, EntryRef, FixedClock, OrderedBatch, PersistentStore, PublishFirstStore};
use std::io::{BufRead, Write};
use std::{
    env, io,
    path::Path,
    sync::{Arc, Barrier},
    thread,
    time::Instant,
};

fn next(entry: Option<EntryRef<'_, [u8]>>) -> ([Change<Vec<u8>>; 1], u64) {
    let v = entry.map_or(0, |e| u64::from_be_bytes(e.value.try_into().unwrap())) + 1;
    ([Change::set(v.to_be_bytes().to_vec())], v)
}
enum Store<const S: bool> {
    Early(PublishFirstStore<S>),
    Strict(PersistentStore<S>),
}
impl<const S: bool> Store<S> {
    fn open(path: &Path, early: bool) -> io::Result<Self> {
        if early {
            Ok(Self::Early(PublishFirstStore::open_with_shards_and_clock(
                path,
                8,
                FixedClock::new(),
            )?))
        } else {
            Ok(Self::Strict(PersistentStore::open_with_shards_and_clock(
                path,
                8,
                FixedClock::new(),
            )?))
        }
    }
    fn incr(&self, n: usize) -> io::Result<u64> {
        let increment = |b: &mut OrderedBatch<'_>| {
            let mut out = 0;
            for _ in 0..n {
                let ([change], value) = next(b.entry(0));
                b.set(0, change)?;
                b.finish_command()?;
                out = value;
            }
            Ok(out)
        };
        match self {
            Self::Early(db) => db.ordered_batch(&[b"ctr"], increment),
            Self::Strict(db) => db.ordered_batch(&[b"ctr"], increment),
        }
    }
    fn get(&self) -> io::Result<u64> {
        let f = |v: Option<&[u8]>| v.map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap()));
        match self {
            Self::Early(db) => db.read(b"ctr", f),
            Self::Strict(db) => db.read(b"ctr", f),
        }
    }
    fn cut(&self) -> io::Result<()> {
        match self {
            Self::Early(db) => db.checkpoint(),
            Self::Strict(db) => db.checkpoint(),
        }
    }
}
fn run<const S: bool>(args: &[String]) -> io::Result<()> {
    let db = Arc::new(Store::<S>::open(Path::new(&args[3]), args[1] == "early")?);
    if args[4] == "loop" {
        let mut joins = Vec::new();
        println!("ready");
        for line in io::stdin().lock().lines() {
            match line?.as_str() {
                "get" => println!("read {:?}", db.get()),
                "inc" => {
                    let db = Arc::clone(&db);
                    joins.push(thread::spawn(move || {
                        println!("ack {:?}", db.incr(1));
                        io::stdout().flush().unwrap();
                    }));
                }
                "cut" => {
                    let db = Arc::clone(&db);
                    joins.push(thread::spawn(move || {
                        println!("cut {:?}", db.cut());
                        io::stdout().flush().unwrap();
                    }));
                }
                "end" => break,
                _ => panic!(),
            };
            io::stdout().flush()?;
        }
        for j in joins {
            j.join().unwrap();
        }
    } else {
        let workers = args[4].parse::<usize>().unwrap();
        let slots = args[5].parse::<usize>().unwrap();
        let n = args[6].parse::<usize>().unwrap();
        let sample_reads = args.get(7).is_some_and(|s| s == "read");
        let bar = Barrier::new(workers + usize::from(sample_reads));
        let done = std::sync::atomic::AtomicBool::new(false);
        let mut reads = Vec::new();
        let start = Instant::now();
        let mut all = thread::scope(|s| {
            let reader = sample_reads.then(|| {
                s.spawn(|| {
                    bar.wait();
                    let mut previous = 0;
                    while !done.load(std::sync::atomic::Ordering::Acquire) {
                        let t = Instant::now();
                        let now = db.get().unwrap();
                        reads.push(t.elapsed().as_nanos() as u64);
                        assert!(now >= previous);
                        previous = now;
                        thread::sleep(std::time::Duration::from_micros(30));
                    }
                })
            });
            let threads = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut lat = Vec::new();
                        bar.wait();
                        for _ in 0..n {
                            let t = Instant::now();
                            db.incr(slots).unwrap();
                            lat.push(t.elapsed().as_nanos() as u64)
                        }
                        lat
                    })
                })
                .collect::<Vec<_>>();
            let results = threads
                .into_iter()
                .flat_map(|j| j.join().unwrap())
                .collect::<Vec<_>>();
            done.store(true, std::sync::atomic::Ordering::Release);
            if let Some(t) = reader {
                t.join().unwrap();
            }
            results
        });
        let elapsed = start.elapsed();
        all.sort_unstable();
        let final_v = db.get()?;
        assert_eq!(final_v, (workers * slots * n) as u64);
        reads.sort_unstable();
        let read_p99 = if reads.is_empty() {
            0.0
        } else {
            reads[(reads.len() * 99 - 1) / 100] as f64 / 1000.
        };
        let pss = std::fs::read_to_string("/proc/self/smaps_rollup")?
            .lines()
            .find_map(|s| s.strip_prefix("Pss:"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        println!(
            "{} {} {} {} {} {} {:.1} {:.2} {} {:.2} {}",
            args[1],
            args[2],
            workers,
            slots,
            n,
            final_v,
            final_v as f64 / elapsed.as_secs_f64(),
            all[(all.len() * 99 - 1) / 100] as f64 / 1000.,
            reads.len(),
            read_p99,
            pss
        );
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let args = env::args().collect::<Vec<_>>();
    if args[2] == "sync" {
        run::<true>(&args)
    } else {
        run::<false>(&args)
    }
}
