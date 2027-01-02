use super::*;
use crate::connection::{Connection, TurnState};
use crate::session::Delivery;
use std::{net::TcpListener, sync::mpsc};

fn two_shards() -> Source {
    Source::Explicit(Topology {
        own: "a".into(),
        shards: ["a", "b"]
            .map(|id| Shard {
                id: id.into(),
                address: ([127, 0, 0, 1], 0).into(),
                password: Vec::new(),
            })
            .into(),
    })
}

#[test]
fn query_budget_keeps_the_existing_absolute_deadline() {
    let before = Instant::now() + Duration::from_secs(5);
    let initial = query_deadline();
    assert!((before..=Instant::now() + Duration::from_secs(5)).contains(&initial));
    let _user = User::enter(b"caller", initial);
    assert_eq!(query_deadline(), initial);
    {
        let expired = Instant::now();
        let _user = User::enter(b"nested", expired);
        assert_eq!(query_deadline(), expired);
        assert!(check_deadline().is_err());
    }
    assert_eq!(query_deadline(), initial);
}

#[test]
fn dispatch_distinguishes_local_and_embedded_queries_across_topology_changes() {
    let query = Coordinator::default();
    let client = Record::new(-1);
    let args = Args::Borrowed(&[b"TS.QUERYINDEX", b"site=x"]);
    let dispatch = || query.dispatch(0, RespVersion::Resp2, args, Auth::default(), &client);
    assert!(matches!(dispatch().unwrap(), Dispatch::Local));
    *query.source.lock().unwrap() = two_shards();
    let deadline = query_deadline();
    let _user = User::enter(b"caller", deadline);
    assert!(matches!(dispatch().unwrap(), Dispatch::Embedded(at) if at == deadline));
    for command in [
        &[b"TS.QUERYINDEX".as_slice(), b"LOCAL", b"site=x"][..],
        &[b"TS.MGET", b"LOCAL", b"FILTER", b"site=x"],
        &[b"ts.mrange", b"-", b"+", b"local", b"FILTER", b"site=x"],
        &[b"TS.MREVRANGE", b"-", b"+", b"LOCAL", b"FILTER", b"site=x"],
    ] {
        assert!(matches!(
            query
                .dispatch(
                    0,
                    RespVersion::Resp2,
                    Args::Borrowed(command),
                    Auth::default(),
                    &client
                )
                .unwrap(),
            Dispatch::Local
        ));
    }
    *query.source.lock().unwrap() = Source::default();
    assert!(matches!(dispatch().unwrap(), Dispatch::Local));
}

#[test]
fn pending_shard_query_arms_the_reactor_deadline_before_any_reply() {
    let waiters = Waiters::default();
    let query = &waiters.timeseries;
    *query.source.lock().unwrap() = two_shards();
    // Hold completion independently of the five-second query timeout.
    let (send, submitted) = mpsc::channel();
    assert!(
        query
            .execute
            .set(Arc::new(move |task| {
                send.send(task).unwrap();
            }))
            .is_ok()
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let mut peer = Connection::<std::net::TcpStream>::new(listener.accept().unwrap().0).unwrap();
    let mut delivery = Delivery::new(&waiters);
    waiters.clients.register(&peer.session.record);
    let db = crate::memory::Memory::new(4);
    let slot = 2;
    let step = |peer: &mut Connection, delivery: &mut Delivery<'_>| {
        assert!(
            peer.step_with_session(
                &db,
                0,
                delivery,
                slot,
                &mut TurnState::default(),
                #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))]
                None,
            )
            .unwrap()
        );
    };
    peer.rx
        .extend_from_slice(b"*2\r\n$13\r\nTS.QUERYINDEX\r\n$6\r\nsite=x\r\n");
    peer.buffered = true;
    step(&mut peer, &mut delivery);
    let task = submitted.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(peer.session.wait_deadline(), Some(task.deadline));
    assert_eq!(delivery.deadlines.first(), Some(&(task.deadline, slot)));
    // A spurious event must rearm the same deadline, and a completed
    // query must retire it before this slot can be reused.
    step(&mut peer, &mut delivery);
    assert_eq!(delivery.deadlines.len(), 1);
    assert_eq!(delivery.deadlines.first(), Some(&(task.deadline, slot)));
    *task.reply.lock().unwrap() = Some(b"*0\r\n".to_vec());
    step(&mut peer, &mut delivery);
    assert!(peer.session.wait.is_none());
    assert!(delivery.deadlines.is_empty());
    peer.unregister(&mut delivery, slot);
}

#[test]
fn retained_query_bytes_count_one_payload_per_local_or_remote_row() -> io::Result<()> {
    let hit = Hit {
        key: b"k".to_vec(),
        labels: vec![
            (b"g".to_vec(), b"x".to_vec()),
            (b"site".to_vec(), b"a".to_vec()),
        ],
        columns: Some(vec![vec![(9_007_199_254_740_993, 1.)], vec![(2, 3.)]]),
        ..Default::default()
    };
    let sample_bytes = 2 * (size_of::<Vec<Sample>>() + size_of::<Sample>());
    let payload = 8 + 2 * size_of::<(Vec<u8>, Vec<u8>)>() + sample_bytes;
    assert_eq!(hit.sample_bytes(), sample_bytes);
    assert_eq!(hit.owned_bytes(), 2 * size_of::<Hit>() + payload);
    let row = Row {
        hit,
        encoded: Some(vec![0; 20]),
        source: Some(vec![0; 30]),
    };
    assert_eq!(row.owned_bytes(), 2 * size_of::<Row>() + payload + 50);
    let mut budget = QueryBudget::default();
    budget.charge(MAX_QUERY_BYTES - row.owned_bytes())?;
    budget.charge(row.owned_bytes())?;
    assert!(budget.charge(1).is_err());
    Ok(())
}
