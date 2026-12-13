#[test]
fn queued_binary_arguments_outlive_the_callers_slices() {
    let memory = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&memory);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut c = runtime.connect(version);
        let mut data = *b"x\0z\xff";
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            c.command(&[b"mSeT", &data[..2], &data[1..], &data[2..], b""]).unwrap(),
            b"+QUEUED\r\n"
        );
        data.fill(b'q');
        assert_eq!(c.command(&[b"EXEC"]).unwrap(), b"*1\r\n+OK\r\n");
        let key = b"x\0";
        assert_eq!(
            c.command(&[b"MGET", key, b"z\xff", key]).unwrap(),
            b"*3\r\n$3\r\n\0z\xff\r\n$0\r\n\r\n$3\r\n\0z\xff\r\n"
        );
        assert_eq!(c.command(&[b"DEL", key, b"z\xff"]).unwrap(), b":2\r\n");
    }
}
