//! Common oracle for the existing read admission and completion protocol.
//! Uses normal tracking configuration/publication; no failure injection or I/O.
use super::*;
use nazo_state::ByteStore;

fn read_command(parts: &[&[u8]], staged: bool) -> Read {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for part in parts {
        let start = bytes.len();
        bytes.extend_from_slice(part);
        spans.push((start, bytes.len()));
    }
    read(Args::from_spans(&bytes, &spans), staged)
}

fn client(record: &Arc<Record>) -> Client {
    Client {
        record: Arc::downgrade(record),
        ..Client::default()
    }
}

fn invalidation(key: &[u8]) -> Vec<u8> {
    let mut reply = b">2\r\n$10\r\ninvalidate\r\n*1\r\n".to_vec();
    resp::bulk(&mut reply, Some(key));
    reply
}

#[test]
fn pending_reads_keep_ticket_and_publication_order_through_finish_and_drop() {
    assert!(CURRENT.with_borrow(Option::is_none));
    let outside = read_command(&[b"GET", b"outside"], false);
    assert!(matches!(&outside.0, Reading::None));
    outside.finish(true);

    let store = ByteStore::new(4);
    let hub = Arc::new(Hub::default());
    hub.ensure(&store).unwrap();
    let reader = Record::new(1);
    reader.fields.lock().unwrap().protocol = RespVersion::Resp3;
    reader.attach_tracking(&hub);
    hub.configure(&reader, Some(client(&reader)));
    let writer = Record::new(2);
    {
        let _scope = hub.enter(&writer, false);
        assert!(hub.enabled.load(Ordering::Acquire));
        assert!(!writer.tracking.load(Ordering::Relaxed));
        let inactive = read_command(&[b"GET", b"inactive"], false);
        assert!(matches!(&inactive.0, Reading::None));
        inactive.finish(true);
        assert!(hub.state.lock().unwrap().keys.is_empty());
    }

    let scope = hub.enter(&reader, false);
    let pending = read_command(&[b"MGET", b"a", b"a", b"b"], false);
    let ticket = match &pending.0 {
        Reading::Pending {
            client,
            ticket,
            keys,
            ..
        } => {
            assert_eq!(*client, reader.id);
            assert_eq!(
                keys.iter().map(AsRef::as_ref).collect::<Vec<&[u8]>>(),
                [b"a", b"b"]
            );
            *ticket
        }
        _ => panic!("eligible read did not retain a pending ticket"),
    };
    {
        let state = hub.state.lock().unwrap();
        assert_eq!(state.keys.len(), 2);
        for key in [b"a".as_slice(), b"b"] {
            let slot = &state.keys[key];
            assert!(slot.clients.is_empty());
            assert_eq!(slot.pending[&reader.id], (ticket, true));
        }
    }
    {
        // A different real writer publishes while the read is still pending.
        let _writer = hub.enter(&writer, false);
        store.put(b"a", b"new", None).unwrap();
    }
    {
        let state = hub.state.lock().unwrap();
        assert_eq!(
            state.keys[b"a".as_slice()].pending[&reader.id],
            (ticket, false)
        );
        assert_eq!(
            state.keys[b"b".as_slice()].pending[&reader.id],
            (ticket, true)
        );
    }
    assert_eq!(store.get_owned(b"a").as_deref(), Some(b"new".as_slice()));
    pending.finish(true);
    {
        let state = hub.state.lock().unwrap();
        assert!(!state.keys.contains_key(b"a".as_slice()));
        let b = &state.keys[b"b".as_slice()];
        assert!(b.pending.is_empty());
        assert_eq!(b.clients.iter().copied().collect::<Vec<_>>(), [reader.id]);
    }
    let mut pushes = Vec::new();
    assert!(!reader.drain_pushes(&mut pushes));
    assert_eq!(pushes, invalidation(b"a"));

    // A failed command and an ordinarily dropped token cannot publish a read.
    read_command(&[b"GET", b"rejected"], false).finish(false);
    drop(read_command(&[b"GET", b"dropped"], false));
    {
        let state = hub.state.lock().unwrap();
        assert!(!state.keys.contains_key(b"rejected".as_slice()));
        assert!(!state.keys.contains_key(b"dropped".as_slice()));
        assert_eq!(state.keys.len(), 1);
    }
    {
        let _writer = hub.enter(&writer, false);
        store.put(b"a", b"again", None).unwrap();
        store.put(b"b", b"next", None).unwrap();
    }
    pushes.clear();
    assert!(!reader.drain_pushes(&mut pushes));
    assert_eq!(pushes, invalidation(b"b"));
    assert!(hub.state.lock().unwrap().keys.is_empty());
    drop(scope);
    assert!(CURRENT.with_borrow(Option::is_none));
}

#[test]
fn staged_reads_use_atomic_context_before_configuration_is_published() {
    let store = ByteStore::new(4);
    let hub = Arc::new(Hub::default());
    hub.ensure(&store).unwrap();
    let record = Record::new(1);
    record.attach_tracking(&hub);
    let scope = hub.enter(&record, true);
    {
        let no_atomic = read_command(&[b"GET", b"no-atomic"], true);
        assert!(matches!(&no_atomic.0, Reading::None));
        no_atomic.finish(true);
    }
    {
        let _atomic = atomic();
        hub.configure(&record, Some(client(&record)));
        assert!(!record.tracking.load(Ordering::Relaxed));
        assert!(hub.current_client(record.id).is_some());
        let ordinary = read_command(&[b"GET", b"ordinary"], false);
        assert!(matches!(&ordinary.0, Reading::None));
        ordinary.finish(true);
        let staged = read_command(&[b"MGET", b"b", b"a", b"a"], true);
        assert!(matches!(&staged.0, Reading::Staged(..)));
        staged.finish(true);
        read_command(&[b"GET", b"rejected"], true).finish(false);
        drop(read_command(&[b"GET", b"dropped"], true));
        for parts in [&[b"GET".as_slice()][..], &[b"SET", b"write", b"value"]] {
            let ignored = read_command(parts, true);
            assert!(matches!(&ignored.0, Reading::None));
            ignored.finish(true);
        }
        CURRENT.with_borrow(|current| {
            let log = current.as_ref().unwrap().atomic.as_ref().unwrap();
            assert_eq!(log.events.len(), 2);
            assert!(matches!(&log.events[0], Event::Configure(Some(_))));
            let Event::Read(keys) = &log.events[1] else {
                panic!("staged successful read lost its ordered history");
            };
            assert_eq!(
                keys.iter().map(AsRef::as_ref).collect::<Vec<&[u8]>>(),
                [b"a", b"b"]
            );
        });
        let state = hub.state.lock().unwrap();
        assert!(state.clients.is_empty());
        assert!(state.keys.is_empty());
        // The normal Atomic drop discards this unpublished history.
    }
    assert!(hub.current_client(record.id).is_none());
    assert!(!record.tracking.load(Ordering::Relaxed));
    assert!(hub.state.lock().unwrap().keys.is_empty());
    hub.configure(&record, Some(client(&record)));
    assert!(record.tracking.load(Ordering::Relaxed));
    let staged_without_atomic = read_command(&[b"GET", b"no-atomic"], true);
    assert!(matches!(&staged_without_atomic.0, Reading::None));
    staged_without_atomic.finish(true);
    read_command(&[b"GET", b"published"], false).finish(true);
    assert!(
        hub.state.lock().unwrap().keys[b"published".as_slice()]
            .clients
            .contains(&record.id)
    );
    drop(scope);
    assert!(CURRENT.with_borrow(Option::is_none));
}
