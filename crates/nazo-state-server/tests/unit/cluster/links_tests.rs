use super::*;
use std::{net::TcpListener, path::Path};

#[test]
fn links_follow_socket_ownership_and_membership() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut outbound = Link::new(
        TcpStream::connect_timeout(&address, std::time::Duration::from_secs(3)).unwrap(),
        false,
    );
    let tcp = listener.accept().unwrap().0;
    #[cfg(feature = "tls")]
    let tcp = TcpStream::bus(tcp).unwrap();
    let mut inbound = Link::new(tcp, true);
    let mut state = State::restore(Path::new(""), address, 16379).unwrap();
    let mut peer = state.own.clone();
    peer.id = "b".repeat(40);
    let links = Links::default();
    assert!(
        links
            .associate(&state, &mut outbound, peer.id.as_bytes())
            .is_err()
    );
    state.nodes.insert(peer.id.clone(), peer.clone());
    links
        .associate(&state, &mut outbound, peer.id.as_bytes())
        .unwrap();
    links
        .associate(&state, &mut inbound, peer.id.as_bytes())
        .unwrap();
    let mut out = Vec::new();
    links.reply(&state, RespVersion::Resp2, &mut out);
    let rows = std::str::from_utf8(&out).unwrap();
    assert!(rows.starts_with("*2\r\n*12\r\n$9\r\ndirection\r\n$2\r\nto\r\n"));
    assert!(rows.contains("$4\r\nfrom\r\n"));
    assert_eq!(rows.matches(&peer.id).count(), 2);
    drop(outbound);
    out.clear();
    links.reply(&state, RespVersion::Resp3, &mut out);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!(
            "*1\r\n%6\r\n$9\r\ndirection\r\n$4\r\nfrom\r\n$4\r\nnode\r\n$40\r\n{}\r\n$11\r\ncreate-time\r\n:{}\r\n$6\r\nevents\r\n$1\r\nr\r\n$21\r\nsend-buffer-allocated\r\n:0\r\n$16\r\nsend-buffer-used\r\n:0\r\n",
            peer.id, inbound.created
        )
    );
    links.disconnect(Some(&peer.id));
    let mut out = Vec::new();
    links.reply(&state, RespVersion::Resp3, &mut out);
    assert_eq!(out, b"*0\r\n");
}
