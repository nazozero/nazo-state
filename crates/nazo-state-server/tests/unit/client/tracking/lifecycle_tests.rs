//! The same observer and protocol oracles run on the inherited PR and candidate.
use super::*;
use nazo_state::{ByteStore, Change, EntryRef};
use std::time::Instant;

#[derive(Default)]
struct Observed {
    store: ByteStore,
    subscriptions: Mutex<Vec<Weak<KeyObserver>>>,
    fail: AtomicBool,
}
impl Observed {
    fn live(&self) -> usize {
        self.subscriptions
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.strong_count() != 0)
            .count()
    }
}
impl Engine for Observed {
    fn observe_keys(&self, observer: &Arc<KeyObserver>) -> io::Result<()> {
        self.subscriptions
            .lock()
            .unwrap()
            .push(Arc::downgrade(observer));
        self.store.observe_keys(observer);
        if self.fail.load(Ordering::Relaxed) {
            Err(io::Error::other("injected observer registration failure"))
        } else {
            Ok(())
        }
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&self.store, key, f)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&self.store, key, f)
    }
    fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        Engine::put(&self.store, key, val, deadline)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&self.store, key)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&self.store, entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&self.store, keys)
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&self.store, key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&self.store, key, at, accept)
    }
    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&self.store)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&self.store, keys, read)
    }
}

fn command(hub: &Arc<Hub>, db: &Observed, record: &Arc<Record>, args: &[&[u8]]) {
    let mut data = Vec::new();
    let spans: Vec<_> = args
        .iter()
        .map(|arg| {
            let start = data.len();
            data.extend_from_slice(arg);
            (start, data.len())
        })
        .collect();
    let mut out = Vec::new();
    assert!(
        hub.command(
            db,
            &Registry::default(),
            record,
            Args::from_spans(&data, &spans),
            &mut out
        )
        .unwrap()
    );
    assert_eq!(out, resp::OK);
}
fn record(hub: &Arc<Hub>, id: i64) -> Arc<Record> {
    let record = Record::new(id);
    record.attach_tracking(hub);
    record.fields.lock().unwrap().protocol = RespVersion::Resp3;
    record
}

#[test]
fn unused_tracking_releases_the_storage_subscription_on_off_or_close() {
    for close in [false, true] {
        let db = Observed::default();
        let hub = Arc::new(Hub::default());
        let client = record(&hub, 1);
        command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
        assert_eq!(db.live(), 1);
        if close {
            client.forget_tracking();
        } else {
            command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"OFF"]);
        }
        assert_eq!(
            db.live(),
            0,
            "an unused subscription survived the last client"
        );
        Engine::put(&db, b"native", b"value", None).unwrap();
        assert_eq!(
            Engine::get(&db, b"native", |v| v.unwrap().to_vec()).unwrap(),
            b"value"
        );
    }
}

#[test]
fn retained_reads_keep_the_subscription_until_the_original_key_is_invalidated() {
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    let client = record(&hub, 1);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    hub.begin_read(client.id, vec![Arc::from(b"old".as_slice())])
        .finish(true);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"OFF"]);
    assert_eq!(
        db.live(),
        1,
        "OFF must preserve the inherited lazy key registration"
    );
    Engine::put(&db, b"old", b"changed", None).unwrap();
    assert!(hub.state.lock().unwrap().keys.is_empty());
    assert_eq!(
        db.live(),
        0,
        "the last stale key must not pin all later writes"
    );
    let mut pushes = Vec::new();
    client.drain_pushes(&mut pushes);
    assert!(pushes.is_empty());
}

#[test]
fn off_then_on_preserves_the_existing_read_registration() {
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    let client = record(&hub, 1);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    hub.begin_read(client.id, vec![Arc::from(b"old".as_slice())])
        .finish(true);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"OFF"]);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    Engine::put(&db, b"old", b"changed", None).unwrap();
    let mut pushes = Vec::new();
    client.drain_pushes(&mut pushes);
    assert_eq!(pushes, b">2\r\n$10\r\ninvalidate\r\n*1\r\n$3\r\nold\r\n");
    assert_eq!(db.live(), 1);
}

#[test]
fn retired_prefix_generation_cannot_deliver_to_the_next_subscription() {
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    let client = record(&hub, 1);
    let writer = record(&hub, 2);
    let on: &[&[u8]] = &[b"CLIENT", b"TRACKING", b"ON", b"BCAST", b"PREFIX", b"p"];
    command(&hub, &db, &client, on);
    let scope = hub.enter(&writer, false);
    Engine::put(&db, b"prefix", b"old", None).unwrap();
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"OFF"]);
    command(&hub, &db, &client, on);
    drop(scope);
    let mut pushes = Vec::new();
    client.drain_pushes(&mut pushes);
    assert!(
        pushes.is_empty(),
        "the old scope crossed a prefix generation"
    );
    Engine::put(&db, b"prefix", b"new", None).unwrap();
    client.drain_pushes(&mut pushes);
    assert_eq!(pushes, b">2\r\n$10\r\ninvalidate\r\n*1\r\n$6\r\nprefix\r\n");
    assert_eq!(db.live(), 1);
}

#[test]
#[allow(dropping_copy_types)] // The inherited ensure returns () for this common oracle.
fn queued_preparation_survives_another_clients_last_off_and_retires_on_drop() {
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    let client = record(&hub, 1);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    let first = hub.ensure(&db).unwrap();
    let second = hub.ensure(&db).unwrap();
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"OFF"]);
    assert_eq!(db.live(), 1);
    drop(first);
    assert_eq!(db.live(), 1);
    drop(second);
    assert_eq!(
        db.live(),
        0,
        "discarded queued configuration retained an observer"
    );
}

#[test]
fn failed_registration_and_unwinding_do_not_retain_the_observer() {
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    db.fail.store(true, Ordering::Relaxed);
    assert!(hub.ensure(&db).is_err());
    assert_eq!(db.live(), 0);
    db.fail.store(false, Ordering::Relaxed);
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _prepared = hub.ensure(&db).unwrap();
        assert_eq!(db.live(), 1);
        panic!("injected queued operation unwind");
    }));
    assert!(unwind.is_err());
    assert_eq!(db.live(), 0, "an unwound preparation retained an observer");
    let client = record(&hub, 1);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    assert_eq!(db.live(), 1);
}

#[test]
fn concurrent_preparations_share_one_registration_and_release_the_last_owner() {
    use std::{sync::Barrier, thread};
    let db = Observed::default();
    let hub = Arc::new(Hub::default());
    let prepared = Barrier::new(5);
    let release = Barrier::new(5);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let _prepared = hub.ensure(&db).unwrap();
                prepared.wait();
                release.wait();
            });
        }
        prepared.wait();
        assert_eq!(db.live(), 1);
        assert_eq!(db.subscriptions.lock().unwrap().len(), 1);
        release.wait();
    });
    assert_eq!(db.live(), 0);
    let client = record(&hub, 1);
    command(&hub, &db, &client, &[b"CLIENT", b"TRACKING", b"ON"]);
    Engine::put(&db, b"next", b"value", None).unwrap();
    assert_eq!(db.live(), 1);
}
