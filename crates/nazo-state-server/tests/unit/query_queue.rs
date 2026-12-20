use super::*;

#[test]
fn reservation_covers_payload_and_spans_until_task_drop() {
    let args = Args::Borrowed(&[b"search", b"", b"x\0y"]);
    let charge = 9 + 3 * std::mem::size_of::<(usize, usize)>();
    let initial = MAX_PENDING_BYTES - charge;
    let pending = Arc::new(AtomicUsize::new(initial));
    let queued = QueuedArgs::capture(args, &pending).unwrap();
    assert_eq!(pending.load(Ordering::Acquire), MAX_PENDING_BYTES);
    assert!(QueuedArgs::capture(args, &pending).is_none());
    assert_eq!(pending.load(Ordering::Acquire), MAX_PENDING_BYTES);
    std::thread::spawn(move || {
        let parts = queued.as_args();
        assert_eq!(parts.at(0), b"search");
        assert_eq!(parts.at(1), b"");
        assert_eq!(parts.at(2), b"x\0y");
    })
    .join()
    .unwrap();
    assert_eq!(pending.load(Ordering::Acquire), initial);
}

#[test]
fn full_and_disconnected_release_budget() {
    use std::sync::mpsc::{TrySendError, sync_channel};
    let args = Args::Borrowed(&[b"PING", b"k"]);
    let pending = Arc::new(AtomicUsize::new(0));
    let capture = || QueuedArgs::capture(args, &pending).unwrap();
    let used = || pending.load(Ordering::Acquire);
    let (tx, rx) = sync_channel(64);
    for _ in 0..64 {
        assert!(tx.try_send(capture()).is_ok());
    }
    let before = used();
    assert!(before > 0);
    assert!(matches!(tx.try_send(capture()), Err(TrySendError::Full(_))));
    assert_eq!(used(), before);
    drop(rx);
    assert_eq!(used(), 0);
    assert!(matches!(
        tx.try_send(capture()),
        Err(TrySendError::Disconnected(_))
    ));
    assert_eq!(used(), 0);
}

#[test]
fn disconnected_queue_can_start_again() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let queue = Queue(std::sync::Mutex::new(Some(sender)));
    let submit = |task| {
        queue.submit(
            task,
            "query-test",
            || |_: ()| {},
            || std::io::Error::other("full"),
        )
    };
    submit(()).unwrap();
    assert_eq!(submit(()).unwrap_err().to_string(), "full");
    drop(receiver);
    let disconnected = submit(()).unwrap_err();
    assert_eq!(disconnected.kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!(disconnected.to_string(), "full");
    submit(()).unwrap();
}

#[test]
fn panicked_worker_publishes_failure_after_client_drops() {
    let client = crate::client::Record::new(1);
    let weak = Arc::downgrade(&client);
    drop(client);
    let reply = std::sync::Mutex::new(false);
    run_worker(
        || {
            let _guard = reply.lock().unwrap();
            panic!("worker failed");
        },
        weak,
        || {
            *reply.lock().unwrap_or_else(|err| err.into_inner()) = true;
        },
    );
    assert!(*reply.lock().unwrap_or_else(|err| err.into_inner()));
}
