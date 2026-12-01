use crate::{Change, DurableStore};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64,Ordering};
use std::time::{Duration,Instant};

const CAP:usize=65536;
type Db=DurableStore<String,Vec<u8>>;
static NEXT:AtomicU64=AtomicU64::new(0);

struct Scratch(PathBuf);
impl Scratch{
    fn new()->Self{
        let p=std::env::var_os("NAZO_TEST_DIRECTORY").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let path=p.join(format!("nazo-split-tests-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn open(&self)->Db {Db::open(&self.0).unwrap()}
    fn inode(&self)->u64 {fs::metadata(self.0.join("state.wal")).unwrap().ino()}
    fn eof(&self)->u64 {fs::metadata(self.0.join("state.wal")).unwrap().len()}
}
impl Drop for Scratch{
    fn drop(&mut self){fs::remove_dir_all(&self.0).unwrap();}
}
fn peek(db:&Db,k:&str)->Option<Vec<u8>>{
    db.read(k,|v|v.cloned()).unwrap()
}

#[test]
#[ignore = "requires NAZO_BOUNDARY_LAYOUT and NAZO_BOUNDARY_CAPACITY=65536"]
fn two_rotations_and_no_user_retry_preserve_cold_and_deleted_members(){
    let t=Scratch::new();
    let s=t.open();
    let ino=t.inode();
    s.transaction(["hot".into(),"cold".into()],|_|([Change::set(vec![1]),Change::set(vec![7])],())).unwrap();
    s.insert("deleted".into(),vec![8]).unwrap();
    s.remove("deleted".into()).unwrap();
    s.insert_until("ttl".into(),vec![9],Instant::now()+Duration::from_millis(25)).unwrap();
    let small=Vec::from([3,4,5,6]);
    let a=small.as_ptr();
    s.insert("native".into(),small).unwrap();
    assert!(s.read("native",|v|v.unwrap().as_ptr()==a).unwrap());
    for i in 2..40 {s.insert("hot".into(),vec![i]).unwrap();}
    assert!(t.eof()>4096+CAP as u64+20);
    s.checkpoint().unwrap();
    assert_ne!(ino,t.inode());
    drop(s);
    let s=t.open();
    assert_eq!(peek(&s,"hot"),Some(vec![39]));
    assert_eq!(peek(&s,"cold"),Some(vec![7]));
    assert_eq!(peek(&s,"deleted"),None);
    // No replay of the application operation before reclaiming the old inode.
    s.checkpoint().unwrap();
    assert_eq!(ino,t.inode());
    assert_eq!(t.eof(),4096+CAP as u64+20);
    drop(s);
    std::thread::sleep(Duration::from_millis(30));
    let s=t.open();
    assert_eq!(peek(&s,"hot"),Some(vec![39]));
    assert_eq!(peek(&s,"cold"),Some(vec![7]));
    assert_eq!(peek(&s,"deleted"),None);
    assert_eq!(peek(&s,"ttl"),None);
    assert_eq!(peek(&s,"native"),Some(vec![3,4,5,6]));
}

#[test]
#[ignore = "requires NAZO_BOUNDARY_LAYOUT and NAZO_BOUNDARY_CAPACITY=65536"]
fn inline_oversize_interleaves_with_external_records(){
    let t=Scratch::new();
    let s=t.open();
    let big=vec![93;CAP+1];
    s.insert("first".into(),vec![1]).unwrap();
    s.insert("big".into(),big.clone()).unwrap();
    s.insert("last".into(),vec![2]).unwrap();
    assert!(t.eof()>2*CAP as u64);
    drop(s);
    let s=t.open();
    assert_eq!(peek(&s,"first"),Some(vec![1]));
    assert_eq!(peek(&s,"big"),Some(big.clone()));
    assert_eq!(peek(&s,"last"),Some(vec![2]));
    // With an oversized snapshot, later records still use the empty pool.
    s.checkpoint().unwrap();
    s.insert("third".into(),vec![3]).unwrap();
    drop(s);
    let s=t.open();
    assert_eq!(peek(&s,"third"),Some(vec![3]));
    assert_eq!(peek(&s,"big"),Some(big));
}

#[test]
#[ignore = "requires NAZO_BOUNDARY_LAYOUT and NAZO_BOUNDARY_CAPACITY=65536"]
fn spare_alias_cannot_truncate_actual_active_extent(){
    let t=Scratch::new();
    let s=t.open();
    s.insert("committed".into(),vec![8]).unwrap();
    let before=fs::read(t.0.join("state.wal")).unwrap();
    fs::hard_link(t.0.join("state.wal"),t.0.join("state.spare")).unwrap();
    assert_eq!(s.checkpoint().unwrap_err().kind(),ErrorKind::InvalidData);
    assert!(s.insert("bad".into(),vec![0]).is_err());
    drop(s);
    assert_eq!(before,fs::read(t.0.join("state.wal")).unwrap());
    let s=t.open();
    assert_eq!(peek(&s,"committed"),Some(vec![8]));
    assert_eq!(peek(&s,"bad"),None);
}
