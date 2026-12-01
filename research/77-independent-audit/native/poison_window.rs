// External consumer, built with nazo-state/persistence and serde derive.
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize};

#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Key(u8);
thread_local! {
    static GATE: RefCell<Option<(SyncSender<()>, Receiver<()>)>> = const { RefCell::new(None) };
}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
        if let Some((entered, resume)) = GATE.take() {
            entered.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    }
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).unwrap());
    let mode = std::env::args().nth(2).unwrap();
    let store = DurableStore::<Key, u8>::open_with_shards(&dir, 2).unwrap();
    store.insert(Key(1), 7).unwrap();
    let bytes = std::fs::read(dir.join("state.wal")).unwrap();
    std::fs::create_dir(dir.join("checkpoint.tmp")).unwrap();
    let callbacks = AtomicUsize::new(0);
    let (entered, hashed) = sync_channel(0);
    let (release, resume) = sync_channel(0);
    std::thread::scope(|scope| {
        let store_ref = &store;
        let callbacks_ref = &callbacks;
        let mode_ref = &mode;
        let caller = scope.spawn(move || {
            GATE.replace(Some((entered, resume)));
            let mark = || { callbacks_ref.fetch_add(1, Ordering::SeqCst); };
            match mode_ref.as_str() {
                "update" => store_ref.update(Key(1), |_| { mark(); (Change::set(9), ()) }),
                "transaction" => store_ref.transaction([Key(1), Key(2)], |_| {
                    mark(); ([Change::set(9), Change::set(9)], ())
                }),
                "read" => store_ref.read(&Key(1), |_| mark()),
                "read_many" => store_ref.read_many_dyn(&[&Key(1), &Key(2)], |_| mark()),
                _ => panic!("unknown mode"),
            }
        });
        hashed.recv_timeout(Duration::from_secs(10)).unwrap();
        let checkpoint_error = store.checkpoint().unwrap_err();
        assert!(store.read(&Key(1), |_| panic!("already poisoned")).is_err());
        release.send(()).unwrap();
        let caller_error = caller.join().unwrap().unwrap_err();
        println!("mode={mode} checkpoint_error={checkpoint_error} caller_error={caller_error} callbacks_after_poison={}", callbacks.load(Ordering::SeqCst));
    });
    assert_eq!(callbacks.load(Ordering::SeqCst), usize::from(mode == "update" || mode == "transaction"));
    assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), bytes);
    drop(store);
    let reopened = DurableStore::<Key, u8>::open_with_shards(dir, 2).unwrap();
    let pair = reopened.read_many_dyn(&[&Key(1), &Key(2)], |v| (v[0].copied(), v[1].copied())).unwrap();
    assert_eq!(pair, (Some(7), None));
    println!("reopened={pair:?}; WAL unchanged");
}
