use nazo_state::PersistentStore;
use std::{
    fs::{self,OpenOptions}, io::{self,Read,Write,Seek,SeekFrom}, path::Path,
    time::{Duration,Instant},
};
type Db = PersistentStore<false>;
fn key(i:usize)->[u8;8]{(i as u64).to_be_bytes()}
fn value(i:usize,len:usize)->Vec<u8>{
    (0..len).map(|j|((i.wrapping_mul(317)^j.wrapping_mul(129)^j.rotate_right(5))%251)as u8).collect()
}
fn seed(p:&Path,count:usize,size:usize)->io::Result<()>{
    let db=Db::open_with_shards(p,4)?;
    let live=Instant::now()+Duration::from_secs(86400);
    for i in 0..count {
        db.put(&key(i),&value(i,size),(i%3==0).then_some(live))?;
    }
    let short=Instant::now()+Duration::from_secs(2);
    db.put(b"renew",&value(4097,96*1024),Some(short))?;
    db.put(b"gone",b"expired",Some(short))?;
    db.checkpoint()?;
    assert!(db.set_expiration(b"renew",None)?);
    db.put(b"tail",b"last complete frame",None)?;
    db.durability_barrier()?;
    drop(db);
    Ok(())
}
fn verify(db:&Db,count:usize,size:usize)->io::Result<()>{
    for i in 0..count{
        let v=value(i,size);
        db.read(&key(i),|got|assert_eq!(got,Some(v.as_slice())))?;
        if i%3==0 {
            assert!(db.ttl(&key(i))?.unwrap().unwrap()>Duration::from_secs(23*3600));
        } else {assert_eq!(db.ttl(&key(i))?,Some(None));}
    }
    db.read(b"gone",|v|assert!(v.is_none()))?;
    db.read(b"tail",|v|assert_eq!(v,Some(b"last complete frame".as_slice())))?;
    db.read(b"renew",|v|assert_eq!(v,Some(value(4097,96*1024).as_slice())))?;
    assert_eq!(db.ttl(b"renew")?,Some(None));
    Ok(())
}
#[cfg(windows)]fn cpu()->f64{
    #[link(name="kernel32")]unsafe extern "system"{fn GetCurrentProcess()->isize;fn GetProcessTimes(proc:isize,create:*mut u64,exit:*mut u64,kernel:*mut u64,user:*mut u64)->i32;}
    let(mut c,mut e,mut k,mut u)=(0,0,0,0);
    assert_ne!(unsafe{GetProcessTimes(GetCurrentProcess(),&mut c,&mut e,&mut k,&mut u)},0);
    (k+u)as f64*100.
}
#[cfg(unix)]fn cpu()->f64{
    unsafe extern "C"{fn clock()->std::os::raw::c_long;}
    unsafe{clock() as f64*1000.}
}
#[cfg(windows)]fn cycles()->u64{
    #[link(name="kernel32")]unsafe extern "system" {fn GetCurrentProcess()->isize;fn QueryProcessCycleTime(process:isize,cycles:*mut u64)->i32;}
    let mut n=0;assert_ne!(unsafe{QueryProcessCycleTime(GetCurrentProcess(),&mut n)},0);n
}
#[cfg(unix)]fn cycles()->u64{0}
fn main()->io::Result<()> {
    let argv:Vec<_>=std::env::args().skip(1).collect();
    let p=Path::new(&argv[1]);let n=argv[2].parse().unwrap();let sz=argv[3].parse().unwrap();
    let wal=p.join("state.wal");
    match argv[0].as_str(){
        "seed"=>seed(p,n,sz)?,
        "time"=>{
            let iterations=if std::env::var_os("NAZO_REPLAY_TRACE").is_some(){1}else{4};
            for iteration in 0..iterations{
                let c=cpu();let k=cycles();let t=Instant::now();
                let db=Db::open_with_shards(p,4)?;
                let wall=t.elapsed().as_nanos();let ticks=cycles()-k;let used=cpu()-c;
                verify(&db,n,sz)?;
                println!("TIME {iteration} {wall} {used} {ticks}");
            }
        }
        "contract"=>{
            let original=fs::metadata(&wal)?.len();
            {let mut f=OpenOptions::new().append(true).open(&wal)?;
             f.write_all(b"partial")?;f.sync_all()?;}
            let db=Db::open_with_shards(p,4)?;
            assert_eq!(fs::metadata(&wal)?.len(),original);
            verify(&db,n,sz)?;
            db.put(b"after-recovery",b"second commit",None)?;
            db.durability_barrier()?;drop(db);
            let db=Db::open_with_shards(p,4)?;
            verify(&db,n,sz)?;
            db.read(b"after-recovery",|v|assert_eq!(v,Some(b"second commit".as_slice())))?;
            drop(db);
            let mut file=OpenOptions::new().read(true).write(true).open(&wal)?;
            let length=file.seek(SeekFrom::End(-1))?+1;
            let mut b=[0];file.read_exact(&mut b)?;b[0]^=1;
            file.seek(SeekFrom::End(-1))?;file.write_all(&b)?;file.sync_all()?;drop(file);
            let err=Db::open_with_shards(p,4).err().expect("corrupt complete frame accepted");
            assert_eq!(err.kind(),io::ErrorKind::InvalidData);
            assert_eq!(fs::metadata(&wal)?.len(),length);
            println!("PASS {original} {length}");
        }
        _=>unreachable!(),
    }
    Ok(())
}
