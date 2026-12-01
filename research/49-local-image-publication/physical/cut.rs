use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    env, io::{self, Write}, path::Path,
    sync::{Arc, Condvar, Mutex, mpsc}, thread, time::{Duration, Instant},
};

const MARK: u64 = 888_888;
const GROUPS: usize = 12;
static PHASE: (Mutex<u8>, Condvar) = (Mutex::new(0), Condvar::new());

#[derive(Deserialize)]
struct Value(u64);
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 == MARK && thread::current().name() == Some("s49-checkpoint") {
            let (guard, notify) = &PHASE;
            let mut phase = guard.lock().unwrap();
            if *phase == 0 {
                *phase = 1;
                notify.notify_all();
                while *phase == 1 {
                    phase = notify.wait(phase).unwrap();
                }
            }
        }
        serializer.serialize_u64(self.0)
    }
}
type Db = DurableStore<u64, Value>;
fn keys(i: usize) -> [u64; 3] {
    let base = 100 + i as u64 * 3;
    [base, base + 1, base + 2]
}
fn set(db: &Db, group: usize, generation: u64) -> io::Result<()> {
    db.transaction(keys(group), |_| (
        [Change::set(Value(generation)), Change::set(Value(generation)),
         if generation % 2 == 0 { Change::Delete } else { Change::set(Value(generation)) }], ()))
}
fn val(db: &Db, k: u64) -> io::Result<Option<u64>> {
    db.read(&k, |v| v.map(|v| v.0))
}
fn line(s: &str) {
    let mut out = io::stdout().lock();
    writeln!(out, "{s}").unwrap();
    out.flush().unwrap();
}
fn check(db: &Db) -> io::Result<()> {
    assert_eq!(val(db, 1)?, Some(MARK));
    assert_eq!(val(db, 2)?, Some(90));
    assert_eq!(val(db, 3)?, None);
    for i in 0..GROUPS {
        let [a, b, c] = keys(i);
        let g = val(db, a)?.unwrap();
        assert_eq!(val(db, b)?, Some(g));
        assert_eq!(val(db, c)?, (g % 2 == 1).then_some(g));
        line(&format!("state {i} {g}"));
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let db = Arc::new(Db::open_with_shards(Path::new(&args[1]), 64)?);
    match args[2].as_str() {
        "init" => {
            db.insert(1, Value(MARK))?;
            db.insert(2, Value(90))?;
            db.insert_until(3, Value(91), Instant::now())?;
            for i in 0..GROUPS { set(&db, i, 1)?; }
            db.checkpoint()?;
        }
        "check" => check(&db)?,
        "run" => {
            let g: u64 = args[3].parse().unwrap();
            let checkpoint_db = db.clone();
            let checkpoint = thread::Builder::new().name("s49-checkpoint".into()).spawn(move || {
                let r = checkpoint_db.checkpoint();
                line(&format!("checkpoint {}", if r.is_ok() { "ok" } else { "error" }));
                r
            })?;
            let (lock, notify) = &PHASE;
            let mut phase = lock.lock().unwrap();
            while *phase == 0 { phase = notify.wait(phase).unwrap(); }
            drop(phase);
            let (tx, rx) = mpsc::channel();
            let workers: Vec<_> = (0..GROUPS).map(|i| {
                let db = db.clone();
                let tx = tx.clone();
                thread::spawn(move || {
                    if set(&db, i, g).is_ok() {
                        line(&format!("ack {i} {g}"));
                        tx.send(i).ok();
                    }
                })
            }).collect();
            drop(tx);
            // At least four independent dirty transactions must actually return
            // while a resident serializer is suspended with its own shard held.
            for _ in 0..4 { rx.recv_timeout(Duration::from_secs(8)).unwrap(); }
            line("gate four-acks");
            *lock.lock().unwrap() = 2;
            notify.notify_all();
            let _ = checkpoint.join().unwrap();
            for w in workers { w.join().unwrap(); }
            line(&format!("health {}", if val(&db, 1).is_ok() { "ok" } else { "error" }));
        }
        _ => panic!("unknown operation"),
    }
    Ok(())
}
