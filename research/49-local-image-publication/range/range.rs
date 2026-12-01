use nazo_state::{DurableStore, Change};
use serde::{Deserialize, Serialize, Serializer};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant, SystemTime};

unsafe extern "C" { fn nazo_range_phase(phase: i32); }
fn phase(p:i32) { unsafe { nazo_range_phase(p) } }

#[derive(Deserialize)]
struct Value(u64);
type Gate = (u64, Arc<Barrier>, Arc<Barrier>);
thread_local! {
    static ORDER: RefCell<Option<Vec<u64>>> = const {RefCell::new(None)};
    static GATE: RefCell<Option<Gate>> = const {RefCell::new(None)};
}
impl Serialize for Value {
    fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error> {
        ORDER.with_borrow_mut(|order| { if let Some(order)=order { order.push(self.0); } });
        GATE.with_borrow_mut(|slot| {
            if slot.as_ref().is_some_and(|(value,_,_)| *value==self.0) {
                let (_,entered,resume)=slot.take().unwrap();
                entered.wait(); resume.wait();
            }
        });
        self.0.serialize(s)
    }
}
fn main() {
    let args:Vec<_>=std::env::args().collect();
    let dir=PathBuf::from(&args[1]); let expect=&args[2]; let old=dir.join("old"); let new=dir.join("new");
    std::fs::create_dir_all(&old).unwrap();
    phase(0);
    let s=Arc::new(DurableStore::<u64,Value>::open_with_shards(&new,64).unwrap());
    s.transaction(std::array::from_fn::<_,128,_>(|i|i as u64), |_|(std::array::from_fn(|i|Change::set(Value(i as u64))),())).unwrap();
    ORDER.with_borrow_mut(|slot| *slot=Some(Vec::new()));
    s.checkpoint().unwrap();
    let order=ORDER.with_borrow_mut(|slot|slot.take().unwrap());
    assert_eq!(order.len(),128);
    let (gate,key)=(order[0],*order.last().unwrap());
    let entered=Arc::new(Barrier::new(2)); let resume=Arc::new(Barrier::new(2));
    let worker={
        let s=s.clone(); let entered=entered.clone(); let resume=resume.clone();
        std::thread::spawn(move||{
            GATE.with_borrow_mut(|slot|*slot=Some((gate,entered,resume)));
            s.checkpoint()
        })
    };
    entered.wait(); phase(1);
    let latest=SystemTime::UNIX_EPOCH + Duration::new(i64::MAX as u64,999_999_999);
    let orig=latest - Duration::from_secs(10);
    let d=Instant::now().checked_add(orig.duration_since(SystemTime::now()).unwrap()).unwrap();
    s.insert_until(key,Value(1729),d).unwrap();
    std::fs::copy(new.join("state.wal"),old.join("state.wal")).unwrap();
    resume.wait(); worker.join().unwrap().unwrap(); drop(s);
    phase(2);
    let reopen=|dir| DurableStore::<u64,Value>::open_with_shards(dir,16)
        .and_then(|s|s.read(&key,|v|v.map(|v|v.0)));
    let old_result=reopen(&old); assert_eq!(old_result.unwrap(),Some(1729));
    let new_result=reopen(&new);
    println!("same UTC/monotonic trajectory; old WAL recovered 1729; acknowledged checkpoint result {:?}",new_result);
    if expect=="negative" {
        let err=new_result.unwrap_err(); assert_eq!(err.kind(),std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("monotonic clock range"));
    } else { assert_eq!(new_result.unwrap(),Some(1729)); }
}
