use nazo_state::{FixedClock, WriteStore};
use std::{fs, io, path::PathBuf, sync::Arc, thread, time::{Duration, Instant}};
fn main() -> io::Result<()> {
    let path=PathBuf::from(std::env::var_os("JOIN_DIR").unwrap());
    let mode=std::env::var("JOIN_MODE").unwrap();
    let wait=|name:&str| {let t=Instant::now();while !path.join(name).exists() {assert!(t.elapsed()<Duration::from_secs(5));thread::yield_now();}};
    let db=Arc::new(WriteStore::open_with_shards_and_clock(path.join("db"),4,FixedClock::new())?);
    let deadline=Instant::now()+Duration::from_millis(if mode=="live"{60_000}else{180});
    db.put(b"PERMANENT-join-check",b"present",None)?;
    db.put(b"FINITE-join-check",b"finite",Some(deadline))?;
    let checkpoint=|name:&str| {let handle=db.clone();thread::Builder::new().name(name.to_owned()).spawn(move||handle.checkpoint()).unwrap()};
    let p=checkpoint("cut-primary");
    wait("capturing");
    let early=matches!(mode.as_str(),"live"|"early"|"cross");
    let mut f=early.then(||checkpoint("cut-follower"));
    if early {wait("enrolled");}
    let expire=||thread::sleep(deadline.saturating_duration_since(Instant::now())+Duration::from_millis(5));
    if mode=="cross" {expire();}
    fs::write(path.join("advance"),[])?;
    wait("marked");
    if matches!(mode.as_str(),"early"|"late"|"stale") {expire();}
    if !early {f=Some(checkpoint("cut-follower"));wait("enrolled");}
    fs::write(path.join("publish"),[])?;
    p.join().unwrap()?;f.unwrap().join().unwrap()?;
    drop(db);
    let image=fs::read(path.join("db/state.wal"))?;
    let has=|key:&[u8]|image.windows(key.len()).any(|s|s==key);
    assert!(has(b"PERMANENT-join-check"));
    let reopened=WriteStore::open(path.join("db"))?;
    reopened.read(b"PERMANENT-join-check",|x|assert_eq!(x,Some(&b"present"[..])))?;
    reopened.read(b"FINITE-join-check",|x|assert_eq!(x.is_some(),mode=="live"))?;
    println!("{},{},{}",mode,fs::metadata(path.join("images"))?.len(),has(b"FINITE-join-check"));
    Ok(())
}
