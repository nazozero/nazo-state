use nazo_state::{ByteStore, DurableStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

fn ack(version: RespVersion, kind: &str, name: &str, count: usize) -> Vec<u8> {
    let tag = if version == RespVersion::Resp2 {
        '*'
    } else {
        '>'
    };
    format!(
        "{tag}3\r\n${}\r\n{kind}\r\n${}\r\n{name}\r\n:{count}\r\n",
        kind.len(),
        name.len()
    )
    .into_bytes()
}

#[test]
fn subscriptions_follow_the_runtime_even_when_storage_is_shared() {
    let store = ByteStore::new(4);
    let local = EmbeddedCommands::memory(&store);
    let other = EmbeddedCommands::memory(&store);
    let version = RespVersion::Resp2;
    let mut sub = local.connect(version);
    let mut publisher = local.connect(version);
    let mut outsider = other.connect(version);
    assert_eq!(
        sub.command(&[b"SUBSCRIBE", b"news"]).unwrap(),
        ack(version, "subscribe", "news", 1)
    );

    let subscribers: &[&[u8]] = &[b"PUBSUB", b"NUMSUB", b"news"];
    assert_eq!(
        publisher.command(subscribers).unwrap(),
        b"*2\r\n$4\r\nnews\r\n:1\r\n"
    );
    assert_eq!(
        outsider.command(subscribers).unwrap(),
        b"*2\r\n$4\r\nnews\r\n:0\r\n"
    );
    assert_eq!(
        outsider.command(&[b"PUBLISH", b"news", b"other"]).unwrap(),
        b":0\r\n"
    );
    assert_eq!(
        publisher.command(&[b"PUBLISH", b"news", b"local"]).unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        sub.drain_pushes().unwrap(),
        b"*3\r\n$7\r\nmessage\r\n$4\r\nnews\r\n$5\r\nlocal\r\n"
    );
    assert!(sub.drain_pushes().unwrap().is_empty());
    drop(sub);
    assert_eq!(
        publisher.command(subscribers).unwrap(),
        b"*2\r\n$4\r\nnews\r\n:0\r\n"
    );
}

fn exercise(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut sub = runtime.connect(version);
    let mut publisher = runtime.connect(version);
    assert_eq!(
        sub.command(&[b"PSUBSCRIBE", b"news*"]).unwrap(),
        ack(version, "psubscribe", "news*", 1)
    );
    let pong = sub.command(&[b"pInG", b"x\0y"]).unwrap();
    if version == RespVersion::Resp2 {
        assert_eq!(pong, b"*2\r\n$4\r\npong\r\n$3\r\nx\0y\r\n");
    } else {
        assert_eq!(pong, b"$3\r\nx\0y\r\n");
    }
    assert_eq!(
        sub.command(&[b"SUBSCRIBE", b"news"]).unwrap(),
        ack(version, "subscribe", "news", 2)
    );
    assert!(sub.command(&[b"UNSUBSCRIBE", b"news"]).unwrap().is_empty());
    assert_eq!(
        sub.drain_pushes().unwrap(),
        ack(version, "unsubscribe", "news", 1)
    );

    {
        assert_eq!(publisher.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        for args in [
            &[b"SET".as_slice(), b"publication-data", b"committed"][..],
            &[b"PUBLISH", b"news", b"value"],
        ] {
            assert_eq!(publisher.command(args).unwrap(), b"+QUEUED\r\n");
        }
        assert_eq!(
            publisher.command(&[b"EXEC"]).unwrap(),
            b"*2\r\n+OK\r\n:1\r\n"
        );
    }
    let tag = if version == RespVersion::Resp2 {
        '*'
    } else {
        '>'
    };
    let message =
        format!("{tag}4\r\n$8\r\npmessage\r\n$5\r\nnews*\r\n$4\r\nnews\r\n$5\r\nvalue\r\n")
            .into_bytes();
    assert_eq!(sub.drain_pushes().unwrap(), message);
    assert_eq!(
        publisher.command(&[b"GET", b"publication-data"]).unwrap(),
        b"$9\r\ncommitted\r\n"
    );
    assert!(
        sub.command(&[b"PUNSUBSCRIBE", b"news*"])
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        sub.drain_pushes().unwrap(),
        ack(version, "punsubscribe", "news*", 0)
    );

    assert_eq!(sub.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for command in [
        &[b"PSUBSCRIBE".as_slice(), b"news*"][..],
        &[b"PUBLISH", b"news", b"value"],
        &[b"PUNSUBSCRIBE", b"news*"],
        &[b"PUBSUB", b"NUMPAT"],
    ] {
        assert_eq!(sub.command(command).unwrap(), b"+QUEUED\r\n");
    }
    let mut expected = b"*4\r\n".to_vec();
    expected.extend(ack(version, "psubscribe", "news*", 1));
    expected.extend_from_slice(b":1\r\n");
    expected.extend(ack(version, "punsubscribe", "news*", 0));
    expected.extend_from_slice(b":0\r\n");
    assert_eq!(sub.command(&[b"EXEC"]).unwrap(), expected);
    // Removing the final membership inside EXEC must not discard the message
    // that was accepted earlier in that same transaction.
    assert_eq!(sub.drain_pushes().unwrap(), message);
    assert_eq!(sub.command(&[b"PING"]).unwrap(), b"+PONG\r\n");

    assert_eq!(
        sub.command(&[b"WATCH", b"watch-publication"]).unwrap(),
        b"+OK\r\n"
    );
    publisher
        .command(&[b"SET", b"watch-publication", b"v"])
        .unwrap();
    assert_eq!(sub.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for command in [
        &[b"PSUBSCRIBE".as_slice(), b"news*"][..],
        &[b"PUBLISH", b"news", b"discarded"],
    ] {
        assert_eq!(sub.command(command).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        sub.command(&[b"EXEC"]).unwrap(),
        if version == RespVersion::Resp2 {
            b"*-1\r\n".as_slice()
        } else {
            b"_\r\n"
        }
    );
    assert_eq!(
        publisher.command(&[b"PUBSUB", b"NUMPAT"]).unwrap(),
        b":0\r\n"
    );
    assert!(sub.drain_pushes().unwrap().is_empty());
    assert_eq!(sub.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        sub.command(&[b"SSUBSCRIBE", b"news"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        sub.command(&[b"EXEC"]).unwrap(),
        b"*1\r\n-ERR SSUBSCRIBE isn't allowed for a DENY BLOCKING client\r\n"
    );
}

#[test]
fn embedded_pattern_delivery_and_atomic_publications() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    exercise(&runtime, RespVersion::Resp2);
    exercise(&runtime, RespVersion::Resp3);
}

#[test]
fn durable_publications_commit_data_and_subscriptions_are_transient() {
    let path = std::env::temp_dir().join(format!("nazo-pubsub-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    {
        let store = DurableStore::open_with_shards(&path, 4).unwrap();
        let runtime = EmbeddedCommands::sync(&store);
        exercise(&runtime, RespVersion::Resp2);
        exercise(&runtime, RespVersion::Resp3);
        let mut sub = runtime.connect(RespVersion::Resp3);
        sub.command(&[b"PSUBSCRIBE", b"persistent-looking*"])
            .unwrap();
    }
    {
        let store = DurableStore::open_with_shards(&path, 8).unwrap();
        let runtime = EmbeddedCommands::sync(&store);
        let mut client = runtime.connect(RespVersion::Resp3);
        assert_eq!(
            client.command(&[b"GET", b"publication-data"]).unwrap(),
            b"$9\r\ncommitted\r\n"
        );
        assert_eq!(client.command(&[b"PUBSUB", b"NUMPAT"]).unwrap(), b":0\r\n");
        assert_eq!(
            client
                .command(&[b"PUBLISH", b"persistent-looking-key", b"v"])
                .unwrap(),
            b":0\r\n"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}
