use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};

fn ask(client: &mut EmbeddedConnection<'_, '_>, command: &[&[u8]]) -> Vec<u8> {
    client.command(command).unwrap()
}

#[test]
fn memory_pressure_preserves_ordinary_and_exec_admission_without_scripting() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut control = runtime.connect(version);
        assert_eq!(ask(&mut client, &[b"SET", b"kept", b"value"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"SET", b"queued", b"must-not-commit"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            ask(
                &mut control,
                &[
                    b"CONFIG",
                    b"SET",
                    b"maxmemory-policy",
                    b"noeviction",
                    b"maxmemory",
                    b"1",
                ]
            ),
            b"+OK\r\n"
        );
        assert!(ask(&mut client, &[b"EXEC"]).starts_with(b"-EXECABORT "));
        assert_eq!(ask(&mut client, &[b"GET", b"kept"]), b"$5\r\nvalue\r\n");
        let nil = if version == RespVersion::Resp2 {
            b"$-1\r\n".as_slice()
        } else {
            b"_\r\n"
        };
        assert_eq!(ask(&mut client, &[b"GET", b"queued"]), nil);
        assert!(ask(&mut client, &[b"SET", b"blocked", b"v"]).starts_with(b"-OOM "));

        assert_eq!(
            ask(&mut control, &[b"CONFIG", b"SET", b"maxmemory", b"0"]),
            b"+OK\r\n"
        );
        assert_eq!(ask(&mut client, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"SET", b"after", b"committed"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(ask(&mut client, &[b"GET", b"after"]), b"+QUEUED\r\n");
        assert_eq!(
            ask(&mut client, &[b"EXEC"]),
            b"*2\r\n+OK\r\n$9\r\ncommitted\r\n"
        );
        assert_eq!(ask(&mut client, &[b"GET", b"blocked"]), nil);
    }
}
