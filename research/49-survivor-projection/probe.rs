use fold_probe::{Cost, FoldStats, Store};
use std::{env, fs, io, path::Path, time::Instant};
fn key(n: u64) -> Vec<u8> {
    n.to_le_bytes().to_vec()
}
fn v(n: usize) -> Vec<u8> {
    vec![(n % 251) as u8; 32]
}
fn log(p: &str, n: u128, b: Cost, a: Cost, space: (u64, u64), peak: (u64, u64)) {
    println!(
        "{p}\t{n}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        a.read - b.read,
        a.write - b.write,
        a.file_sync - b.file_sync,
        a.dir_sync - b.dir_sync,
        space.0,
        space.1,
        peak.0.max(space.0),
        peak.1.max(space.1)
    );
}
fn measure(
    s: &Store,
    name: &str,
    op: impl FnOnce() -> io::Result<Option<FoldStats>>,
) -> io::Result<()> {
    let b = s.cost();
    let start = Instant::now();
    let r = op()?;
    let ns = start.elapsed().as_nanos();
    let peak = r.map_or((0, 0), |p| (p.peak_logical, p.peak_allocated));
    log(name, ns, b, s.cost(), s.space()?, peak);
    Ok(())
}
fn open(path: &Path, create: bool) -> io::Result<Store> {
    let t = Instant::now();
    let s = Store::open(path, create)?;
    let ns = t.elapsed().as_nanos();
    log(
        if create { "init" } else { "reopen" },
        ns,
        Cost::default(),
        s.cost(),
        s.space()?,
        (0, 0),
    );
    Ok(s)
}
fn fault(path: &Path, mode: &str) -> io::Result<()> {
    if mode == "init-fault" {
        let s = Store::open(path, true)?;
        for i in 0..3 {
            s.commit(
                i,
                vec![
                    (key(10 + i as u64), Some(v(i))),
                    (key(20 + i as u64), Some(v(10 + i))),
                ],
            )?;
        }
        s.commit(1, vec![(key(20), None), (key(23), Some(v(23)))])?;
        s.commit(2, vec![(key(21), Some(v(41)))])?;
        s.commit(0, vec![(key(22), Some(v(42)))])?;
    } else {
        let s = Store::open(path, false)?;
        if mode == "fold-once" {
            // This mode has no other threads. Used only by the syscall fault harness.
            unsafe {
                env::set_var("FOLD_ARMED", "1");
            }
            if let Err(e) = s.fold() {
                assert!(s.get(&key(10)).is_err());
                assert!(s.commit(2, vec![(key(99), None)]).is_err());
                return Err(e);
            }
        } else {
            for i in 0..3 {
                assert_eq!(s.get(&key(10 + i))?, Some(v(i as usize)));
            }
            for (k, val) in [
                (20, None),
                (21, Some(v(41))),
                (22, Some(v(42))),
                (23, Some(v(23))),
            ] {
                assert_eq!(s.get(&key(k))?, val);
            }
        }
    }
    Ok(())
}
fn run() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let path = Path::new(&args[1]);
    if args.len() == 3 {
        return fault(path, &args[2]);
    }
    let fold = match args[2].as_str() {
        "keep" => false,
        "fold" | "rewrite" => true,
        _ => panic!("unknown arm"),
    };
    let scenario = args[3].as_str();
    let rounds = args[4].parse::<usize>().unwrap();
    let interval = args[5].parse::<usize>().unwrap();
    assert!(rounds > 0 && interval > 0 && ["pinned", "churn", "dense"].contains(&scenario));
    println!(
        "phase\tns\tread_bytes\twrite_bytes\tfile_sync\tdir_sync\tlogical\tallocated\tpeak_logical\tpeak_allocated"
    );
    let mut s = open(path, true)?;
    let n = if scenario == "dense" { 63 } else { 3 };
    measure(&s, "seed", || {
        for i in 0..3 {
            let rows = (i..n)
                .step_by(3)
                .map(|k| {
                    (
                        key(100 + k as u64),
                        Some(vec![k as u8; if scenario == "dense" { 4096 } else { 32 }]),
                    )
                })
                .collect();
            s.commit(i, rows)?;
        }
        Ok(None)
    })?;
    for step in 0..rounds {
        if scenario == "churn" {
            let k = 1000 + step as u64;
            measure(&s, "insert", || {
                s.commit(step % 3, vec![(key(k), Some(v(step)))])?;
                Ok(None)
            })?;
            measure(&s, "delete", || {
                s.commit((step + 1) % 3, vec![(key(k), None)])?;
                Ok(None)
            })?;
        } else {
            measure(&s, "update", || {
                s.commit(step % 3, vec![(key(7), Some(v(step)))])?;
                Ok(None)
            })?;
        }
        if fold && (step + 1) % interval == 0 {
            measure(&s, "fold", || s.fold_mode(args[2] == "fold").map(Some))?;
        }
        if step + 1 == rounds / 2 {
            drop(s);
            s = open(path, false)?;
        }
    }
    if fold {
        for _ in 0..2 {
            measure(&s, "drain", || s.fold_mode(args[2] == "fold").map(Some))?;
        }
    }
    drop(s);
    let s = open(path, false)?;
    measure(&s, "verify", || {
        for k in 0..n {
            assert_eq!(
                s.get(&key(100 + k as u64))?,
                Some(vec![k as u8; if scenario == "dense" { 4096 } else { 32 }])
            );
        }
        if scenario == "churn" {
            for k in 0..rounds {
                assert!(s.get(&key(1000 + k as u64))?.is_none());
            }
        } else {
            assert_eq!(s.get(&key(7))?, Some(v(rounds - 1)));
        }
        Ok(None)
    })?;
    drop(s);
    Ok(())
}
fn main() -> io::Result<()> {
    run()?;
    if let Some(s) = fs::read_to_string("/proc/self/status")?
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
    {
        eprintln!("probe_vm_hwm_kib={}", s.split_whitespace().nth(1).unwrap());
    }
    Ok(())
}
