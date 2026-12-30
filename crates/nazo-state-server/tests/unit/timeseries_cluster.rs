use super::*;
use crate::connection::{Connection, TurnState};
use crate::session::Delivery;
use std::{net::TcpListener, sync::mpsc};

#[test]
fn pending_shard_query_arms_the_reactor_deadline_before_any_reply() {
    let waiters = Waiters::default();
    let query = &waiters.timeseries;
    *query.source.lock().unwrap() = Source::Explicit(Topology {
        own: "a".into(),
        shards: ["a", "b"]
            .map(|id| Shard {
                id: id.into(),
                address: ([127, 0, 0, 1], 0).into(),
                password: Vec::new(),
            })
            .into(),
    });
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
