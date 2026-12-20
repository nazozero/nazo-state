#![cfg(feature = "probabilistic")]

use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn digest_query_boundaries_and_validation_order() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp3);
    let mut ask = |args: &[&[u8]]| client.command(args).unwrap();
    assert!(ask(&[b"TDIGEST.BYRANK", b"d", b"bad"]).ends_with(b"key does not exist\r\n"));
    assert_eq!(ask(&[b"TDIGEST.CREATE", b"d"]), b"+OK\r\n");
    assert_eq!(ask(&[b"TDIGEST.BYRANK", b"d", b"0"]), b"*1\r\n,nan\r\n");
    assert_eq!(ask(&[b"TDIGEST.RANK", b"d", b"0"]), b"*1\r\n:-2\r\n");
    assert_eq!(ask(&[b"TDIGEST.REVRANK", b"d", b"0"]), b"*1\r\n:-2\r\n");
    assert_eq!(ask(&[b"TDIGEST.ADD", b"d", b"3"]), b"+OK\r\n");
    assert_eq!(ask(&[b"SET", b"string", b"v"]), b"+OK\r\n");
    assert!(ask(&[b"TDIGEST.CDF", b"string", b"bad"]).starts_with(b"-WRONGTYPE"));
    assert!(ask(&[b"TDIGEST.ADD", b"string", b"bad"]).starts_with(b"-WRONGTYPE"));
    assert!(ask(&[b"TDIGEST.ADD", b"missing", b"bad"]).ends_with(b"key does not exist\r\n"));
    let before = ask(&[b"TDIGEST.INFO", b"d"]);
    assert!(ask(&[b"TDIGEST.BYRANK", b"d", b"-1"]).starts_with(b"-ERR"));
    assert!(ask(&[b"TDIGEST.ADD", b"d", b"4", b"bad"]).starts_with(b"-ERR"));
    assert_eq!(before, ask(&[b"TDIGEST.INFO", b"d"]));
    // At the only observation the CDF is 0.5. Both directions resolve the tie to zero.
    assert_eq!(
        ask(&[b"TDIGEST.RANK", b"d", b"2", b"3", b"4"]),
        b"*3\r\n:-1\r\n:0\r\n:1\r\n"
    );
    assert_eq!(
        ask(&[b"TDIGEST.REVRANK", b"d", b"2", b"3", b"4"]),
        b"*3\r\n:1\r\n:0\r\n:-1\r\n"
    );
    assert_eq!(
        ask(&[b"TDIGEST.BYRANK", b"d", b"0", b"1"]),
        b"*2\r\n,3\r\n,inf\r\n"
    );
    assert_eq!(ask(&[b"TDIGEST.BYREVRANK", b"d", b"1"]), b"*1\r\n,-inf\r\n");
    assert!(ask(&[b"TDIGEST.MERGE", b"d", b"4294967297", b"d"]).starts_with(b"-ERR wrong number"));
}

#[test]
fn digest_add_commits_the_prefix_before_observation_count_overflows() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp3);
    let mut ask = |args: &[&[u8]]| client.command(args).unwrap();
    assert_eq!(ask(&[b"TDIGEST.CREATE", b"d"]), b"+OK\r\n");
    assert_eq!(ask(&[b"TDIGEST.CREATE", b"two"]), b"+OK\r\n");
    assert_eq!(ask(&[b"TDIGEST.ADD", b"two", b"1", b"1"]), b"+OK\r\n");
    // After 62 iterations of n = 2*n + 2, one more observation fits.
    for _ in 0..62 {
        assert_eq!(
            ask(&[b"TDIGEST.MERGE", b"d", b"2", b"d", b"two"]),
            b"+OK\r\n"
        );
    }
    assert!(ask(&[b"TDIGEST.ADD", b"d", b"5", b"6"]).ends_with(b"overflow detected\r\n"));
    assert_eq!(ask(&[b"TDIGEST.MAX", b"d"]), b",5\r\n");
}
