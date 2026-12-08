use nazo_state::{DurableStore, WriteStore};
use std::{env, fs, io, path::Path, sync::mpsc, thread, time::{Duration, Instant}};

const CALLS: usize = 16;

fn verify(dir: &Path) -> io::Result<()> {
    let keys = fs::read(dir.join("key-order"))?;
    let store = WriteStore::open(dir.join("db"))?;
    for (i, key) in keys.chunks_exact(8).enumerate() {
        if keys[(i + 1) * 8..].chunks_exact(8).any(|later| later == key) { continue; }
        store.read(key, |v| assert_eq!(v, Some(&(i as u64).to_le_bytes()[..])))?;
        assert_eq!(store.ttl(key)?, Some(None));
    }
    Ok(())
}

fn measure_slots(dir: &Path, n: usize) -> io::Result<()> {
    let p = dir.join(format!("layout-{n}"));
    drop(WriteStore::open(&p)?);
    let start = pss()?;
    let store = DurableStore::open_with_shards(&p,n)?;
    let (fixed,engaged,bytes,_) = store.study_coordination();
    println!("layout,{n},{fixed},{engaged},{bytes},{},{}",start,pss()?);
    Ok(())
}

fn pss() -> io::Result<u64> {
    Ok(fs::read_to_string("/proc/self/smaps_rollup")?.lines()
        .find_map(|l|l.strip_prefix("Pss:")).unwrap().split_whitespace()
        .next().unwrap().parse().unwrap())
}

fn saturated(dir: &Path) -> io::Result<()> {
    use std::sync::Barrier;
    let path=dir.join("db");
    drop(WriteStore::open(&path)?);
    let store=DurableStore::open_with_shards(&path,8)?;
    let mut keys=vec![Vec::new();8];
    for i in 0u64.. {
        let k=i.to_le_bytes();
        let lane=&mut keys[store.study_shard(&k)];
        if lane.len()<10 { lane.push(k); }
        if keys.iter().all(|lane|lane.len()==10) { break; }
    }
    let (locked,observed)=mpsc::channel();
    let begin=Barrier::new(81);
    let proceed=Barrier::new(9);
    let (initialized,ready)=mpsc::channel();
    let (mut at_ready,mut at_full)=(0,0);
    thread::scope(|scope|->io::Result<()>{
        let store=&store;
        let mut workers=Vec::new();
        for lane in &keys {
            let k=lane[0];
            let signal=locked.clone(); let proceed=&proceed;
            scope.spawn(move||store.read(&k,|_|{signal.send(()).unwrap();proceed.wait();}).unwrap());
        }
        for _ in 0..8 {observed.recv().unwrap();}
        for key in keys.iter().flatten() {
            let signal=initialized.clone();let begin=&begin;
            workers.push(scope.spawn(move||{
                let val=vec![key[0];16384];
                signal.send(()).unwrap();begin.wait();
                store.put(key,&val,None)
            }));
        }
        for _ in 0..80 {ready.recv().unwrap();}
        at_ready=pss()?;
        begin.wait();
        let now=Instant::now();
        loop {
            let (_,_,_,waiting)=store.study_coordination();
            if waiting==64 && store.study_bypassed()>=16 {break;}
            assert!(now.elapsed()<Duration::from_secs(15),"saturated group did not settle");
            thread::yield_now();
        }
        at_full=pss()?;
        proceed.wait();
        for worker in workers {worker.join().unwrap()?;}
        let (fixed,engaged,bytes,waiting)=store.study_coordination();
        assert_eq!((waiting,engaged),(0,8));assert_eq!(store.study_bypassed(),16);
        println!("saturated,8,{fixed},{engaged},{bytes},{at_ready},{at_full}");
        Ok(())
    })?;
    drop(store);
    let db=WriteStore::open(path)?;
    for k in keys.iter().flatten() {
        db.read(k,|v|assert!(v.is_some_and(|b|b.len()==16384 && b.iter().all(|x|*x==k[0]))))?;
    }
    Ok(())
}

fn run(dir: &Path, mode: &str) -> io::Result<()> {
    if mode == "verify" { return verify(dir); }
    if mode == "saturated" { return saturated(dir); }
    if mode == "layout" {
        for n in [1,64,1024,65536] {measure_slots(dir,n)?;}
        return Ok(());
    }
    let path = dir.join("db");
    drop(WriteStore::open(&path)?);
    let store = DurableStore::open_with_shards(&path, 8)?;
    let anchor = 0u64.to_le_bytes();
    let same = (1u64..).map(u64::to_le_bytes)
        .filter(|k| store.study_shard(k) == store.study_shard(&anchor))
        .take(4).collect::<Vec<_>>();
    let independent = (1u64..).map(u64::to_le_bytes)
        .find(|k| store.study_shard(k) != store.study_shard(&anchor)).unwrap();
    let keys: Vec<_> = (0..CALLS).map(|i| same[i % same.len()]).collect();
    fs::write(dir.join("key-order"), keys.concat())?;
    for key in &same {
        store.put(key, b"old", Some(Instant::now()+Duration::from_secs(60)))?;
    }
    let (locked, ready) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    thread::scope(|scope| -> io::Result<()> {
        let store = &store;
        scope.spawn(move || store.read(&anchor, |_| {
            locked.send(()).unwrap();
            hold.recv().unwrap();
        }).unwrap());
        ready.recv().unwrap();
        let mut writers = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            writers.push(scope.spawn(move || {
                let result = store.put(key, &(i as u64).to_le_bytes(), None);
                if result.is_ok() { fs::write(dir.join(format!("ack-{i}")), [])?; }
                result
            }));
            let start = Instant::now();
            while store.study_waiting(&anchor) != i+1 {
                assert!(start.elapsed() < Duration::from_secs(10), "ready group timed out");
                thread::yield_now();
            }
        }
        // An unrelated shard can mutate while this whole group waits for its reader.
        store.put(&independent, b"free", None)?;
        fs::write(dir.join("arm"), [])?;
        release.send(()).unwrap();
        let mut raw_eio=0;
        let mut fenced=0;
        for writer in writers {
            let response = writer.join().unwrap();
            if mode == "error" {
                let e=response.unwrap_err();
                if e.raw_os_error()==Some(5) { raw_eio+=1; }
                else { assert_eq!(e.kind(),io::ErrorKind::Other);fenced+=1; }
            } else { response?; }
        }
        if mode=="error" {
            assert_eq!(raw_eio+fenced,CALLS);
            assert!(raw_eio>=1);
            fs::write(dir.join("errno"),format!("EIO={raw_eio},fenced={fenced}"))?;
        }
        Ok(())
    })?;
    if mode == "error" {
        assert!(store.read(&independent, |_| ()).is_err());
    } else {
        for (i, key) in keys.iter().enumerate().rev().take(4) {
            store.read(key, |v| assert_eq!(v, Some(&(i as u64).to_le_bytes()[..])))?;
            assert_eq!(store.ttl(key)?, Some(None));
        }
    }
    fs::write(dir.join("done"), [])?;
    if mode == "ack-kill" { loop { thread::park(); } }
    drop(store);
    verify(dir)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    run(Path::new(&args[1]), &args[2])
}
