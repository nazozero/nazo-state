use crate::{Change, DurableStore, Layout};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NUMBER: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_ROOT").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let p = root.join(format!("nazo74-test-{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn layout() -> Layout {
    Layout {lanes: 1, bytes_per_lane: 64 * 1024, witnesses_per_lane: 128, preinitialize: true}
}

fn open(path: &Path) -> DurableStore<String, Vec<u8>> {
    DurableStore::open_layout(path, 32, layout()).unwrap()
}

fn value(s: &DurableStore<String,Vec<u8>>, k: &str) -> Option<Vec<u8>> {
    s.read(k, |v| v.cloned()).unwrap()
}

fn file(p: &Path) -> File {
    OpenOptions::new().read(true).write(true).open(p).unwrap()
}

fn overwrite(p: &Path, at: u64, data: &[u8]) {
    let f = file(p);
    f.write_all_at(data, at).unwrap();
    f.sync_all().unwrap();
}

fn expect_invalid(p: &Path) {
    let e = DurableStore::<String,Vec<u8>>::open_layout(p, 32, layout()).err().unwrap();
    assert_eq!(e.kind(), ErrorKind::InvalidData);
}

#[test]
fn native_dynamic_keys_lifetime_ttl_and_checkpoint() {
    #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
    enum Key { Text(String), Code(u64) }

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct Record { label: String, data: Vec<u8> }

    let dir = Scratch::new();
    let l = Layout {lanes:4, ..layout()};
    let key = Key::Text("cold".into());
    let expiring = Key::Code(42);
    let s = DurableStore::open_layout(&dir.0, 32, l).unwrap();
    let fresh = Record {label:"owned".into(), data: vec![7; 513]};
    let allocation = fresh.data.as_ptr();
    s.insert(key.clone(), fresh).unwrap();
    assert!(s.prepare_read(&key).read(|v| v.unwrap().data.as_ptr()==allocation).unwrap());
    s.transaction([Key::Code(1),Key::Code(2)], |_| ([Change::set(Record{label:"x".into(),data:vec![1]}),Change::set(Record{label:"y".into(),data:vec![1]})],())).unwrap();
    s.insert_until(expiring.clone(), Record{label:"ttl".into(),data:vec![]}, Instant::now()+Duration::from_millis(100)).unwrap();
    s.insert(Key::Code(3), Record{label:"deleted".into(),data:vec![]}).unwrap();
    s.remove(Key::Code(3)).unwrap();
    for step in 2..7 {
        s.insert(Key::Code(1), Record{label:"x".into(),data:vec![step]}).unwrap();
        s.checkpoint().unwrap();
    }
    std::thread::sleep(Duration::from_millis(120));
    drop(s);
    let s=DurableStore::<Key,Record>::open_layout(&dir.0, 32, l).unwrap();
    assert_eq!(s.read(&Key::Code(1),|v|v.map(|v|v.data[0])).unwrap(),Some(6));
    assert_eq!(s.read(&Key::Code(2),|v|v.map(|v|v.data[0])).unwrap(),Some(1));
    assert!(s.read(&Key::Code(3),|v|v.is_none()).unwrap());
    assert!(s.read(&expiring,|v|v.is_none()).unwrap());
    assert_eq!(s.read(&key,|v|v.map(|v|v.data.len())).unwrap(),Some(513));
    s.checkpoint().unwrap();
    drop(s);
    let s=DurableStore::<Key,Record>::open_layout(&dir.0, 32, l).unwrap();
    assert!(s.read(&Key::Code(3),|v|v.is_none()).unwrap());
    s.insert(Key::Code(3), Record{label:"new".into(),data:vec![]}).unwrap();
    assert!(s.read(&Key::Code(3),|v|v.is_some()).unwrap());
}

#[test]
fn capacity_and_user_panic_do_not_publish() {
    use std::cell::Cell;
    let dir=Scratch::new();
    let l=Layout{witnesses_per_lane:1, ..layout()};
    let s=DurableStore::open_layout(&dir.0,32,l).unwrap();
    s.insert(String::from("base"),vec![1]).unwrap();
    let times=Cell::new(0);
    let e=s.transaction(["base".into(),"new".into()],|_|{
        times.set(times.get()+1);
        ([Change::set(vec![2]),Change::set(vec![3])],())
    }).unwrap_err();
    assert_eq!(e.kind(),ErrorKind::WouldBlock);
    assert_eq!(times.get(),1);
    assert_eq!(value(&s,"base"),Some(vec![1]));
    assert_eq!(value(&s,"new"),None);
    s.checkpoint().unwrap();
    let panicked=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.transaction(["base".into()],|_| -> ([Change<Vec<u8>>;1],()) { panic!("aborted update") })));
    assert!(panicked.is_err());
    assert_eq!(value(&s,"base"),Some(vec![1]));
    s.insert("new".into(),vec![3]).unwrap();
    drop(s);
    let s=DurableStore::open_layout(&dir.0,32,l).unwrap();
    assert_eq!(value(&s,"new"),Some(vec![3]));
}

#[test]
fn witnessed_loss_and_intermediate_hole_fail_closed() {
    for which in ["payload","missing-name","middle-witness","clipped-witness-file","torn-witness"] {
        let dir=Scratch::new();
        let s=open(&dir.0);
        s.insert("a".into(),vec![1;81]).unwrap();
        s.insert("b".into(),vec![2;81]).unwrap();
        drop(s);
        let d=dir.0.join("data-00");
        let w=dir.0.join("witness-00");
        match which {
            "payload"=>overwrite(&d,30,&[99]),
            "missing-name"=>fs::remove_file(d).unwrap(),
            "middle-witness"=>overwrite(&w,0,&[0;32]),
            "clipped-witness-file"=>file(&w).set_len(32).unwrap(),
            "torn-witness"=>overwrite(&w,64,&[1,0,0,0]),
            _=>unreachable!(),
        };
        if which=="missing-name" {
            assert_eq!(DurableStore::<String,Vec<u8>>::open_layout(&dir.0,32,layout()).err().unwrap().kind(),ErrorKind::NotFound);
        } else { expect_invalid(&dir.0); }
    }
}

#[test]
fn unwitnessed_data_and_whole_last_witness_loss_are_indistinguishable() {
    let a=Scratch::new();
    let b=Scratch::new();
    let first=open(&a.0);
    let other=open(&b.0);
    for s in [&first,&other] { s.insert("old".into(),vec![1;80]).unwrap(); }
    let record_offset=first.counters().payload_bytes;
    first.insert("lost".into(),vec![2;81]).unwrap();
    let committed=first.counters().payload_bytes-record_offset;
    assert_eq!(value(&first,"lost"),Some(vec![2;81]));
    drop(first);drop(other);
    // B stops after writing exactly A's deterministic transaction 2 data. It
    // never writes a witness. In A that valid witness was ACKed and then lost.
    let mut bytes=vec![0;committed as usize];
    file(&a.0.join("data-00")).read_exact_at(&mut bytes,record_offset).unwrap();
    overwrite(&b.0.join("data-00"),record_offset,&bytes);
    overwrite(&a.0.join("witness-00"),32,&[0;32]);
    for name in ["snapshot","data-00","witness-00",".lock"] {
        assert_eq!(fs::read(a.0.join(name)).unwrap(),fs::read(b.0.join(name)).unwrap());
    }
    for p in [&a.0,&b.0] {
        let s=open(p);
        assert_eq!(value(&s,"old"),Some(vec![1;80]));
        assert_eq!(value(&s,"lost"),None);
    }
}

#[test]
fn dependent_rewrites_and_reclaim_after_reopen_preserve_cold_members() {
    let dir=Scratch::new();
    let l=Layout{lanes:4,bytes_per_lane:1024*1024,witnesses_per_lane:512,..layout()};
    let s=DurableStore::<String, Vec<u8>>::open_layout(&dir.0,64,l).unwrap();
    let batch = ["a".to_string(),"z".to_string()];
    s.transaction(batch, |_|([Change::set(vec![1]),Change::set(vec![1])],())).unwrap();
    std::thread::scope(|scope|{
        for t in 0..4 {
            let s=&s;
            scope.spawn(move || {
                for i in 0..30 {
                    s.insert(format!("dynamic-{t}-{i}"),vec![t,i]).unwrap();
                    s.transaction([format!("x-{t}"),"a".into()],|_|([Change::set(vec![t,i]),Change::set(vec![i])],())).unwrap();
                }
            });
        }
    });
    s.insert("deleted".into(),vec![1]).unwrap();
    s.remove("deleted".into()).unwrap();
    drop(s);
    let s=DurableStore::<String, Vec<u8>>::open_layout(&dir.0,64,l).unwrap();
    assert_eq!(value(&s,"z"),Some(vec![1]));
    assert_eq!(value(&s,"deleted"),None);
    for t in 0..4 { for i in 0..30 {assert_eq!(value(&s,&format!("dynamic-{t}-{i}")),Some(vec![t,i]));} }
    s.checkpoint().unwrap();
    drop(s);
    let s=DurableStore::<String, Vec<u8>>::open_layout(&dir.0,64,l).unwrap();
    assert_eq!(value(&s,"z"),Some(vec![1]));
    assert_eq!(value(&s,"deleted"),None);
    assert_eq!(s.counters().recovery_frames,0);
    assert_eq!(s.counters().recovery_witness_bytes,l.lanes as u64*l.witnesses_per_lane*32);
}
