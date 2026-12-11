#[path = "../support/cache_contract.rs"]
mod contract;

use super::{Directory, RespVersion, Server, frame, hello, message};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn shutdown_normally(mut server: Server, version: RespVersion) {
    let mut client = server.connect();
    hello(&mut client, version);
    client.write_all(&frame(&[b"SHUTDOWN", b"NOW"])).unwrap();
    assert_eq!(
        client.read(&mut [0]).unwrap(),
        0,
        "shutdown closes its peer"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = server.child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(0), "normal shutdown exit");
            break;
        }
        assert!(Instant::now() < deadline, "normal shutdown timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn public_cache_contract_is_shared_by_tcp_and_native_storage() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for mode in [None, Some("write"), Some("sync")] {
            let primary_dir = Directory::new();
            let isolated_dir = Directory::new();
            let primary_path = mode.map(|_| primary_dir.0.as_path());
            let isolated_path = mode.map(|_| isolated_dir.0.as_path());
            let primary = Server::start_mode(primary_path, mode);
            let isolated = Server::start_mode(isolated_path, mode);
            let state = {
                let mut clients = [primary.connect(), primary.connect(), isolated.connect()];
                for client in &mut clients {
                    hello(client, version);
                }
                contract::exercise(
                    &mut |client, args| {
                        clients[client].write_all(&frame(args)).unwrap();
                        message(&mut clients[client], version)
                    },
                    version,
                )
            };
            shutdown_normally(isolated, version);
            shutdown_normally(primary, version);

            let reopened = Server::start_mode(primary_path, mode);
            {
                let mut clients = [reopened.connect(), reopened.connect()];
                for client in &mut clients {
                    hello(client, version);
                }
                contract::reopened(
                    &mut |client, args| {
                        clients[client].write_all(&frame(args)).unwrap();
                        message(&mut clients[client], version)
                    },
                    version,
                    &state,
                    mode.is_some(),
                );
            }
            shutdown_normally(reopened, version);
        }
    }
}
