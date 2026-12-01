use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer};
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Barrier, mpsc};
use std::time::Duration;

type Gate = (mpsc::Sender<()>, mpsc::Receiver<()>);
thread_local! { static SERIALIZE_GATE: RefCell<Option<Gate>> = const { RefCell::new(None) }; }

#[derive(Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
struct Key(u64);

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some((entered, release)) = SERIALIZE_GATE.take() {
            entered.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(8)).unwrap();
        }
        serializer.serialize_u64(self.0)
    }
}

type Db = DurableStore<Key, u64>;

fn put(db: &Db, a: u64, b: u64, generation: u64) {
    let mut entries = vec![(Key(a), 2 * generation), (Key(b), 2 * generation + 1)];
    if generation % 2 == 0 {
        entries.reverse();
    }
    db.replace_many_owned(entries).unwrap();
}

fn remove(db: &Db, a: u64, b: u64) {
    assert_eq!(
        db.remove_many_owned(vec![Key(b), Key(a), Key(b)]).unwrap(),
        2
    );
}

fn read(db: &Db, a: u64, b: u64) -> Option<u64> {
    let a = Key(a);
    let b = Key(b);
    db.read_many_dyn(&[&b, &a, &b], |entries| {
        match [
            entries[0].copied(),
            entries[1].copied(),
            entries[2].copied(),
        ] {
            [None, None, None] => None,
            [Some(right), Some(left), Some(right_again)] => {
                assert_eq!(right_again, right, "one repeated position saw two values");
                assert_eq!(left % 2, 0, "wrong left-hand value");
                assert_eq!(left + 1, right, "one snapshot spanned generations");
                Some(left / 2)
            }
            other => panic!("partial two-key generation {other:?}"),
        }
    })
    .unwrap()
}

// A completed update on b while the callback still holds a's read guard is
// a positive witness that the two keys occupy different shards in this store.
fn cross_shard_key(db: &Db, a: u64) -> u64 {
    for b in 1..=64 {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (progress_tx, progress_rx) = mpsc::channel();
        let distinct = std::thread::scope(|s| {
            s.spawn(move || {
                db.read(&Key(a), |_| {
                    entered_tx.send(()).unwrap();
                    release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                })
                .unwrap();
            });
            entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            s.spawn(move || {
                db.update(Key(b), |_| (Change::Keep, ())).unwrap();
                progress_tx.send(()).unwrap();
            });
            let observed = progress_rx.recv_timeout(Duration::from_millis(120)).is_ok();
            release_tx.send(()).unwrap();
            observed
        });
        if distinct {
            return b;
        }
    }
    panic!("no positively witnessed distinct-shard pair");
}

// Hold the writer inside its own Serialize call after all participating write
// guards have been acquired. A reader enters its call before we resume the writer.
fn held_writer(db: &Db, a: u64, b: u64, inserting: bool) {
    let (hit_tx, hit_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (answer_tx, answer_rx) = mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(move || {
            SERIALIZE_GATE.replace(Some((hit_tx, resume_rx)));
            if inserting {
                put(db, a, b, 0);
            } else {
                remove(db, a, b);
            }
        });
        hit_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        s.spawn(move || {
            ready_tx.send(()).unwrap();
            answer_tx.send(read(db, a, b)).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let early = answer_rx.recv_timeout(Duration::from_millis(40));
        resume_tx.send(()).unwrap();
        assert!(
            matches!(early, Err(mpsc::RecvTimeoutError::Timeout)),
            "reader completed before writer resumed"
        );
        let observed = answer_rx.recv_timeout(Duration::from_secs(4)).unwrap();
        assert_eq!(observed, inserting.then_some(0));
    });
}

const BLOCKS: u64 = 16;
const GENERATIONS: u64 = 8;
const READS: usize = 256;

fn run(dir: &Path, shards: usize) {
    let db = Db::open_with_shards(dir, shards).unwrap();
    let a = 0;
    let b = if shards == 1 {
        1
    } else {
        cross_shard_key(&db, a)
    };
    held_writer(&db, a, b, true);
    held_writer(&db, a, b, false);
    let fence = Barrier::new(2);
    std::thread::scope(|s| {
        s.spawn(|| {
            for block in 0..BLOCKS {
                fence.wait();
                for within in 1..=GENERATIONS {
                    put(&db, a, b, block * GENERATIONS + within);
                    remove(&db, a, b);
                }
                fence.wait();
            }
        });
        for block in 0..BLOCKS {
            fence.wait();
            let mut present = 0;
            let mut empty = 0;
            for _ in 0..READS {
                if let Some(g) = read(&db, a, b) {
                    assert!((block * GENERATIONS + 1..=(block + 1) * GENERATIONS).contains(&g));
                    present += 1;
                } else {
                    empty += 1;
                }
            }
            fence.wait();
            println!("block {shards} {block} {present} {empty}");
        }
    });
    assert_eq!(read(&db, a, b), None);
    drop(db);
    let reopened = Db::open_with_shards(dir, shards).unwrap();
    assert_eq!(read(&reopened, a, b), None);
    let last = BLOCKS * GENERATIONS + 1;
    put(&reopened, a, b, last);
    drop(reopened);
    let reopened = Db::open_with_shards(dir, shards).unwrap();
    assert_eq!(read(&reopened, a, b), Some(last));
    println!("passed {shards} {a} {b} {last}");
}

fn main() {
    let root = std::env::args_os().nth(1).expect("new data root");
    let root = Path::new(&root);
    for (name, shards) in [("same", 1), ("cross", 16)] {
        let dir = root.join(name);
        assert!(!dir.exists());
        run(&dir, shards);
    }
}
