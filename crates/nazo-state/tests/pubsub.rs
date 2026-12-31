use nazo_state::{NazoState, pubsub::PubSub};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn literal_and_pattern_deliveries_share_bytes_and_keep_joint_counts() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(4096, || {});
    assert_eq!(sub.subscribe(b"a"), 1);
    assert_eq!(sub.subscribe_many(&[b"a", b"b", b"a"], false), [1, 2, 2]);
    assert_eq!(sub.psubscribe(b"*"), 3);
    assert_eq!(sub.subscribe_many(&[b"*", b"a", b"*"], true), [3, 4, 4]);
    assert_eq!(sub.subscribe(b"b"), 4);
    assert_eq!(sub.psubscribe(b"a"), 4);
    assert_eq!(sub.unsubscribe(b"missing"), 4);
    assert_eq!(sub.punsubscribe(b"missing"), 4);
    assert_eq!(broker.numsub(&[b"a", b"*", b"a"]), [1, 0, 1]);
    assert_eq!(broker.numpat(), 2);
    assert_eq!(broker.publish(b"a", b"\0payload\xff"), 3);
    let direct = sub.try_recv().unwrap().unwrap();
    assert!(direct.pattern.is_none());
    let mut patterns = Vec::new();
    for _ in 0..2 {
        let message = sub.try_recv().unwrap().unwrap();
        assert!(Arc::ptr_eq(&direct.payload, &message.payload));
        assert!(Arc::ptr_eq(&direct.channel, &message.channel));
        patterns.push(message.pattern.unwrap());
    }
    patterns.sort();
    assert_eq!(
        patterns.iter().map(|x| &**x).collect::<Vec<_>>(),
        [b"*", b"a"]
    );
    assert_eq!(sub.unsubscribe(b"a"), 3);
    assert_eq!(sub.punsubscribe(b"a"), 2);
    assert_eq!(sub.unsubscribe_all().len(), 1);
    let change = sub.unsubscribe_many(&[], false);
    assert_eq!(change.acknowledgements, [(None, 1)]);
    assert_eq!(sub.punsubscribe_all().len(), 1);
    assert!(sub.is_empty());
    assert_eq!(broker.numpat(), 0);
}

#[test]
fn removal_captures_the_accepted_prefix_and_retains_other_patterns() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(4096, || {});
    sub.psubscribe(b"*");
    sub.subscribe(b"a");
    broker.publish(b"a", b"before");
    let removed = sub.unsubscribe_many(&[b"a", b"missing", b"a"], false);
    assert_eq!(removed.pending_messages, 2);
    assert_eq!(
        removed
            .acknowledgements
            .iter()
            .map(|(_, n)| *n)
            .collect::<Vec<_>>(),
        [1, 1, 1]
    );
    broker.publish(b"a", b"after");
    assert_eq!(sub.pending_messages(), 3);
    for payload in [b"before".as_slice(), b"before", b"after"] {
        assert_eq!(&*sub.try_recv().unwrap().unwrap().payload, payload);
    }
    assert!(sub.try_recv().unwrap().is_none());
    assert_eq!(broker.channels(None).len(), 0);
    assert_eq!(broker.numpat(), 1);
    let removed = sub.unsubscribe_many(&[], true);
    assert_eq!(removed.pending_messages, 0);
    assert_eq!(
        removed.acknowledgements,
        [(Some(Arc::<[u8]>::from(b"*".as_slice())), 0)]
    );
    assert_eq!(
        sub.unsubscribe_many(&[], true).acknowledgements,
        [(None, 0)]
    );
}

#[test]
fn batch_memberships_are_atomic_against_concurrent_publication() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(16 << 20, || {});
    let start = Arc::new(Barrier::new(2));
    let publisher = {
        let broker = broker.clone();
        let start = start.clone();
        std::thread::spawn(move || {
            start.wait();
            for _ in 0..12_000 {
                let count = broker.publish(b"abc", b"v");
                assert!(
                    count == 0 || count == 3,
                    "partially visible subscription command: {count}"
                );
            }
        })
    };
    start.wait();
    for _ in 0..1000 {
        sub.subscribe_many(&[b"*", b"a*", b"abc"], true);
        sub.unsubscribe_many(&[], true);
    }
    publisher.join().unwrap();
}

#[test]
fn budget_includes_patterns_and_callbacks_run_after_broker_unlock() {
    let broker = PubSub::default();
    let notifications = Arc::new(AtomicUsize::new(0));
    let mut sub = broker.subscriber(120, {
        let broker = broker.clone();
        let notifications = notifications.clone();
        move || {
            assert_eq!(broker.numpat(), 1);
            notifications.fetch_add(1, Ordering::Relaxed);
        }
    });
    sub.psubscribe(b"long-pattern-*");
    assert_eq!(broker.publish(b"long-pattern-a", b"first"), 1);
    assert_eq!(broker.publish(b"long-pattern-a", b"second"), 0);
    assert_eq!(notifications.load(Ordering::Relaxed), 1);
    assert_eq!(
        sub.try_recv().unwrap_err().kind(),
        std::io::ErrorKind::BrokenPipe
    );
    drop(sub);
    assert_eq!(broker.numpat(), 0);
}

#[test]
fn native_patterns_are_binary_safe_and_instance_scoped() {
    let db = NazoState::new();
    let other = NazoState::new();
    let sub = db.psubscribe(b"[^a-z]\0?*", 4096);
    assert_eq!(other.publish(b"\xff\0x", b"no"), 0);
    assert_eq!(db.publish(b"a\0x", b"no"), 0);
    assert_eq!(db.publish(b"\xff\0x", b"yes"), 1);
    let message = sub.try_recv().unwrap().unwrap();
    assert_eq!(message.pattern.as_deref(), Some(b"[^a-z]\0?*".as_slice()));
    assert_eq!(&*message.payload, b"yes");
}

#[test]
fn publications_are_invisible_until_commit_and_abort_releases_the_budget() {
    let broker = PubSub::default();
    let notifications = Arc::new(AtomicUsize::new(0));
    let mut sub = broker.subscriber(120, {
        let notifications = notifications.clone();
        move || {
            notifications.fetch_add(1, Ordering::Relaxed);
        }
    });
    sub.subscribe(b"a");
    {
        let _abort = broker.publication_batch();
        assert_eq!(broker.publish(b"a", &[0; 50]), 1);
        assert_eq!(broker.publish(b"a", &[0; 50]), 0);
        assert!(sub.try_recv().unwrap().is_none());
        assert_eq!(notifications.load(Ordering::Relaxed), 0);
    }
    assert!(sub.try_recv().unwrap().is_none());
    let commit = broker.publication_batch();
    assert_eq!(broker.publish(b"a", b"committed"), 1);
    assert!(sub.try_recv().unwrap().is_none());
    commit.commit();
    assert_eq!(&*sub.try_recv().unwrap().unwrap().payload, b"committed");
    assert_eq!(notifications.load(Ordering::Relaxed), 1);
}

#[test]
fn nested_publication_abort_keeps_only_the_outer_prefix_and_suffix() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(4096, || {});
    sub.psubscribe(b"*");
    let outer = broker.publication_batch();
    broker.publish(b"a", b"prefix");
    {
        let _inner = broker.publication_batch();
        broker.publish(b"a", b"discarded");
    }
    broker.publish(b"a", b"suffix");
    assert!(sub.try_recv().unwrap().is_none());
    outer.commit();
    for expected in [b"prefix", b"suffix"] {
        assert_eq!(&*sub.try_recv().unwrap().unwrap().payload, expected);
    }
    assert!(sub.try_recv().unwrap().is_none());
}

#[test]
fn channel_globs_preserve_empty_input_and_signed_ranges() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(4096, || {});
    sub.psubscribe(b"*");
    assert_eq!(broker.publish(b"", b""), 0);
    sub.psubscribe(b"");
    assert_eq!(broker.publish(b"", b""), 1);
    sub.psubscribe(b"[\x7f-\x80]");
    assert_eq!(broker.publish(b"A", b""), 2);
    sub.psubscribe(&b"*a".repeat(1001));
    assert_eq!(broker.publish(&vec![b'a'; 1001], b""), 1);
}

#[test]
fn overlapping_rollbacks_cannot_release_later_events() {
    let broker = PubSub::default();
    let mut sub = broker.subscriber(4096, || {});
    sub.subscribe(b"a");
    let first = broker.publication_batch();
    broker.publish(b"a", b"kept");
    let middle = broker.publication_batch();
    broker.publish(b"a", b"discarded");
    let last = broker.publication_batch();
    broker.publish(b"a", b"also discarded");
    drop(middle);
    broker.publish(b"a", b"after rollback");
    drop(last);
    first.commit();
    assert_eq!(sub.try_recv().unwrap().unwrap().payload.as_ref(), b"kept");
    assert!(sub.try_recv().unwrap().is_none());
}

#[test]
fn deferred_inbox_destruction_can_drop_another_subscription() {
    let (done, wait) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        for commit in [false, true] {
            let broker = PubSub::default();
            let mut captured = broker.subscriber(4096, || {});
            captured.subscribe(b"captured");
            let mut sub = broker.subscriber(4096, move || {
                let _ = captured.len();
            });
            sub.subscribe(b"a");
            // A nonempty inbox needs no notification to keep it alive on commit.
            assert_eq!(broker.publish(b"a", b"first"), 1);
            let batch = broker.publication_batch();
            assert_eq!(broker.publish(b"a", b"second"), 1);
            drop(sub);
            if commit {
                batch.commit();
            } else {
                drop(batch);
            }
            assert!(broker.channels(None).is_empty());
        }
        done.send(()).unwrap();
    });
    wait.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    worker.join().unwrap();
}
