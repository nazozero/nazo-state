use nazo_state::{Change, DurableStore, WriteStore};
use std::{env, fs, io, path::Path, sync::mpsc, thread, time::{Duration, Instant}};

fn io_value(key: &str) -> u64 {
    fs::read_to_string("/proc/self/io").unwrap().lines()
        .find_map(|l| l.strip_prefix(key)).unwrap().trim().parse().unwrap()
}

fn wait(mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() { assert!(t.elapsed() < Duration::from_secs(30)); thread::yield_now(); }
}

fn verify(dir: &Path, width: usize) -> io::Result<()> {
    let store = WriteStore::open(dir.join("db"))?;
    for i in 0..16u8 {
        store.read(&[i], |v| {
            let b = v.unwrap();
            assert_eq!(b.len(), width);
            assert!(b.iter().all(|v| *v == i));
        })?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let (dir, medium, mode) = (Path::new(&args[1]), &args[2], args[3].as_str());
    let width: usize = args[4].parse().unwrap();
    let n: usize = args[5].parse().unwrap();
    if mode == "verify" { return verify(dir, width); }
    if medium == "extent" { drop(DurableStore::open(dir.join("db"))?); }
    let store = WriteStore::open_with_shards(dir.join("db"), 8)?;
    for i in 0..16u8 { store.put(&[i], &vec![i; width], None)?; }
    if mode == "ttl" {
        store.put(b"timer", b"live", Some(Instant::now()+Duration::from_secs(120)))?;
    }
    store.sync()?;
    let ticket=store.written_prefix()?.sequence();
    fs::write(dir.join("arm"), [])?;
    let (held,locked) = mpsc::channel();
    let (release,hold) = mpsc::channel();
    let mut bytes=0;
    let mut elapsed=0;
    let fault=matches!(mode,"sync-error"|"retire-error");
    thread::scope(|scope| {
        let db=&store;
        let guard=scope.spawn(move || db.update(b"gate", |_| {
            held.send(()).unwrap();
            hold.recv().unwrap();
            (Change::Keep, ())
        }));
        locked.recv().unwrap();
        let mut h=Vec::new();
        let start=Instant::now();
        let before=io_value("wchar:");
        if mode=="serial" {
            release.send(()).unwrap();
            guard.join().unwrap().unwrap();
            for _ in 0..n { db.checkpoint().unwrap(); }
        } else if mode=="late" {
            h.push(scope.spawn(|| db.checkpoint()));
            wait(|| db.study_cuts()==1);
            release.send(()).unwrap();
            guard.join().unwrap().unwrap();
            wait(|| dir.join("hit").exists());
            for _ in 1..n { h.push(scope.spawn(|| db.checkpoint())); }
            wait(|| db.study_cuts()==n);
            fs::write(dir.join("go"), []).unwrap();
        } else {
            for _ in 0..n { h.push(scope.spawn(|| db.checkpoint())); }
            wait(|| db.study_cuts()==n);
            release.send(()).unwrap();
            guard.join().unwrap().unwrap();
        }
        for r in h { assert_eq!(r.join().unwrap().is_err(),fault); }
        elapsed=start.elapsed().as_nanos();
        bytes=io_value("wchar:")-before;
    });
    let count=fs::read(dir.join("trace"))?.len();
    if fault {
        assert!(store.read(&[1],|_|()).is_err());
    } else {
        assert_eq!(store.written_prefix()?.sequence(),ticket);
        if mode=="ttl" { assert!(store.ttl(b"timer")?.unwrap().is_some()); }
    }
    println!("{medium},{mode},{width},{n},{count},{elapsed},{bytes}");
    fs::write(dir.join("done"), [])?;
    if mode=="kill" { loop { thread::park(); } }
    drop(store);
    // Reopening may finish retired extent cleanup. End this single injected
    // fault before verifying recovery, as the independent old reader does.
    fs::remove_file(dir.join("arm"))?;
    verify(dir,width)
}
