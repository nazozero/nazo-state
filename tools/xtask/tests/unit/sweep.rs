use super::*;
use crate::training::encode_args;
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode};

#[test]
fn sweep_contains_complete_binary_safe_nonblocking_requests() {
    let mut binary = false;
    replay(|args| {
        let mut bytes = Vec::new();
        encode_args(args.iter().map(Arg::bytes), &mut bytes)?;
        let (frame, len) = decode(&bytes, RespVersion::Resp2, Limits::default())?.unwrap();
        assert_eq!(len, bytes.len());
        assert_eq!(
            frame,
            Frame::Array(args.iter().map(|arg| Frame::Bulk(arg.bytes())).collect())
        );
        binary |= args
            .iter()
            .any(|arg| std::str::from_utf8(arg.bytes()).is_err());
        Ok(())
    })
    .unwrap();
    assert!(binary);
}

#[test]
fn failed_request_stops_training_at_the_first_error() {
    let mut sent = 0;
    let err = replay(|_| {
        sent += 1;
        anyhow::bail!("rejected")
    })
    .unwrap_err();
    assert_eq!(sent, 1);
    assert_eq!(err.root_cause().to_string(), "rejected");
}
