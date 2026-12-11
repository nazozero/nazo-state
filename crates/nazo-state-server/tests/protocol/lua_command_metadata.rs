use super::{Directory, RespVersion, Server, frame, hello, message};
use std::io::Write;

#[path = "../support/lua_command_metadata_contract.rs"]
mod contract;

#[test]
fn lua_command_metadata_preserves_tcp_errors_acl_and_write_prefix() {
    for mode in [None, Some("write"), Some("sync")] {
        let directory = Directory::new();
        let server = Server::start_mode(mode.map(|_| directory.0.as_path()), mode);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut socket = server.connect();
            hello(&mut socket, version);
            contract::check(version, |arguments| {
                socket.write_all(&frame(arguments)).unwrap();
                message(&mut socket, version)
            });
        }
    }
}
