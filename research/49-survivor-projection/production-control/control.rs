use nazo_state::{Change, DurableStore};
use std::{env, fs, io, os::unix::fs::MetadataExt, path::Path, time::Instant};

fn phase<T>(path: &Path, name: &str, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    if env::var_os("TRACE49").is_some() { eprintln!("phase {name}"); }
    let start = Instant::now();
    let result = f()?;
    let ns = start.elapsed().as_nanos();
    let (mut bytes, mut blocks) = (0, 0);
    for entry in fs::read_dir(path)? {
        let m = entry?.metadata()?;
        if m.is_file() { bytes += m.len(); blocks += m.blocks()*512; }
    }
    println!("{name}\t{ns}\t{bytes}\t{blocks}");
    Ok(result)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().collect();
    let path = Path::new(&args[1]);
    let maintain = args[2] == "checkpoint";
    let open = || DurableStore::<u64, Vec<u8>>::open_with_shards(path, 16);
    let mut db = phase(path, "init", open)?;
    phase(path, "seed", || {
        for lane in 0..3 {
            let keys: [u64; 21] = std::array::from_fn(|j| 100 + (j*3+lane) as u64);
            db.transaction(keys, |_| (std::array::from_fn(|j| Change::set(vec![(j*3+lane) as u8; 4096])), ()))?;
        }
        Ok(())
    })?;
    for block in 0..16 {
        phase(path, "hot16", || {
            for i in (block*16)..(block*16+16) { db.insert(7, vec![(i%251) as u8; 32])?; }
            Ok(())
        })?;
        if maintain { phase(path, "checkpoint", || db.checkpoint())?; }
        if block == 7 {
            drop(db);
            db = phase(path, "reopen_mid", open)?;
        }
    }
    drop(db);
    let db = phase(path, "reopen_final", open)?;
    phase(path, "verify", || {
        for k in 0..63 {
            assert!(db.read(&(100+k), |v| v.is_some_and(|b| b.len()==4096 && b.iter().all(|&n|n==k as u8)))?);
        }
        assert!(db.read(&7, |v| v.is_some_and(|b| b == &[4;32]))?);
        Ok(())
    })
}
