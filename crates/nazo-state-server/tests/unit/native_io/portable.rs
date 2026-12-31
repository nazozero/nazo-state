use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};

#[test]
fn level_read_and_retired_registration() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut first, _) = listener.accept().unwrap();
    let mut second_writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (second, _) = listener.accept().unwrap();
    let mut poller = Poller::new(1).unwrap();
    let raw = raw_socket;
    poller.add(raw(&first), 0, READ).unwrap();
    writer.write_all(b"ab").unwrap();
    assert_eq!(poller.wait(3000).unwrap(), 1);
    let mut byte = [0];
    first.read_exact(&mut byte).unwrap();
    // Leaving the second byte in the socket must deliver READ again
    // without re-registering, even when driven by an IOCP completion.
    assert_eq!(poller.wait(3000).unwrap(), 1);
    assert!(
        poller
            .events()
            .any(|(id, mask)| id == 0 && mask & READ != 0)
    );
    poller.closing(raw(&first), 0).unwrap();
    drop(first);
    drop(writer);
    poller.add(raw(&second), 0, READ).unwrap();
    // The old registration is still readable at retirement. A late
    // completion cannot report it as the new socket's readiness.
    assert_eq!(poller.wait(20).unwrap(), 0);
    second_writer.write_all(b"x").unwrap();
    assert_eq!(poller.wait(3000).unwrap(), 1);
    assert!(
        poller
            .events()
            .any(|(id, mask)| id == 0 && mask & READ != 0)
    );
    poller.closing(raw(&second), 0).unwrap();
}

#[test]
fn suspended_peer_resumes_in_either_direction() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    let fd = raw_socket(&peer);
    let mut poller = Poller::new(1).unwrap();
    poller.add(fd, 0, READ).unwrap();

    // A pipelined request may arrive while the previous reply awaits the WAL.
    poller.modify(fd, 0, READ, 0).unwrap();
    client.write_all(b"x").unwrap();
    assert_eq!(poller.wait(20).unwrap(), 0);
    poller.modify(fd, 0, 0, WRITE).unwrap();
    assert_eq!(poller.wait(3000).unwrap(), 1);
    assert_eq!(poller.events().next(), Some((0, WRITE)));

    poller.modify(fd, 0, WRITE, 0).unwrap();
    assert_eq!(poller.wait(20).unwrap(), 0);
    poller.modify(fd, 0, 0, READ).unwrap();
    assert_eq!(poller.wait(3000).unwrap(), 1);
    assert_eq!(poller.events().next(), Some((0, READ)));
    poller.closing(fd, 0).unwrap();
}
