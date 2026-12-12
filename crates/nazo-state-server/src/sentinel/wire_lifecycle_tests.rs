use super::*;
use std::{
    net::{SocketAddr, TcpListener},
    sync::{Arc, mpsc},
    thread,
};

struct Monitor {
    owner: Arc<Owner>,
    scripts: super::super::scripts::Queue,
}
impl Monitor {
    fn new() -> Self {
        Self {
            owner: Arc::new(Owner::default()),
            scripts: Default::default(),
        }
    }
    fn stop_and_join(&self) {
        self.owner.request_stop();
        self.scripts.request_stop();
        self.owner.join(&self.scripts).unwrap();
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.owner.request_stop();
        self.scripts.request_stop();
        let _ = self.owner.join(&self.scripts);
    }
}
fn address(socket: SocketAddr) -> Address {
    Address {
        host: socket.ip().to_string(),
        port: socket.port(),
        hostname: None,
    }
}
fn receive_command(socket: &mut TcpStream, args: &[&[u8]]) {
    let expected = encode(args);
    let mut received = vec![0; expected.len()];
    socket.read_exact(&mut received).unwrap();
    assert_eq!(received, expected);
}

#[test]
fn real_ping_reply_then_stop_during_the_next_reply_joins_and_closes_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = address(listener.local_addr().unwrap());
    let (seen, request) = mpsc::channel();
    let peer = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        receive_command(&mut socket, &[b"PING"]);
        socket.write_all(b"+PONG\r\n").unwrap();
        receive_command(&mut socket, &[b"PING"]);
        seen.send(()).unwrap();
        assert_eq!(socket.read(&mut [0; 1]).unwrap(), 0);
    });
    let monitor = Monitor::new();
    let owner = monitor.owner.clone();
    let (done, completed) = mpsc::channel();
    monitor
        .owner
        .spawn(move || {
            let mut link =
                Link::connect(&target, "", "", Duration::from_secs(1), &owner).unwrap();
            assert!(
                matches!(link.command(&[b"PING"], &owner).unwrap(), Value::Text(value) if value == b"PONG")
            );
            done.send(link.command(&[b"PING"], &owner).unwrap_err().kind())
                .unwrap();
        })
        .unwrap();
    request.recv_timeout(Duration::from_secs(5)).unwrap();
    monitor.stop_and_join();
    assert_eq!(
        completed.recv_timeout(Duration::from_secs(5)).unwrap(),
        io::ErrorKind::Interrupted
    );
    peer.join().unwrap();
}

#[test]
fn real_pubsub_connection_stops_with_external_owner_and_joins_the_reader() {
    const HELLO: &[u8] = b"127.0.0.1,26379,aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,1,group,127.0.0.1,6379,1";
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = address(listener.local_addr().unwrap());
    let peer = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        receive_command(&mut socket, &[b"SUBSCRIBE", b"__sentinel__:hello"]);
        let mut response = b"*3\r\n$9\r\nsubscribe\r\n$18\r\n__sentinel__:hello\r\n:1\r\n".to_vec();
        for _ in 0..3 {
            response.extend(encode(&[b"message", b"__sentinel__:hello", HELLO]));
        }
        socket.write_all(&response).unwrap();
        assert_eq!(socket.read(&mut [0; 1]).unwrap(), 0);
    });
    let monitor = Monitor::new();
    let retained = monitor.owner.clone();
    let owner = monitor.owner.clone();
    let (seen, messages) = mpsc::channel();
    let (done, completed) = mpsc::channel();
    monitor
        .owner
        .spawn(move || {
            let mut link =
                Link::connect(&target, "", "", Duration::from_secs(1), &owner)
                    .unwrap()
                    .subscribe(&owner)
                    .unwrap();
            loop {
                match link.messages(&owner) {
                    Ok(batch) if !batch.is_empty() => {
                        assert!(batch.iter().all(|value| value == HELLO));
                        seen.send(batch.len()).unwrap();
                    }
                    Ok(_) => {}
                    Err(error) => {
                        done.send(error.kind()).unwrap();
                        break;
                    }
                }
                thread::park_timeout(Duration::from_millis(1));
            }
        })
        .unwrap();
    assert!(messages.recv_timeout(Duration::from_secs(5)).unwrap() > 0);
    monitor.stop_and_join();
    assert!(retained.stopped());
    assert_eq!(
        completed.recv_timeout(Duration::from_secs(5)).unwrap(),
        io::ErrorKind::Interrupted
    );
    peer.join().unwrap();
}
