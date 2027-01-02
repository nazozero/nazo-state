use super::*;
use std::io::{self, Cursor};

#[test]
fn only_layout_lifecycle_timeouts_can_fall_back() {
    for stage in ["startup", "shutdown"] {
        let error = anyhow::Error::msg(Timeout(stage)).context(Failed("writers"));
        assert!(!fatal(&error));
    }
    for kind in [
        io::ErrorKind::ConnectionReset,
        io::ErrorKind::BrokenPipe,
        io::ErrorKind::TimedOut,
    ] {
        let error = anyhow::Error::new(io::Error::from(kind)).context(Failed("everysec"));
        assert!(fatal(&error));
    }
    for data in [
        b"-ERR failure\r\n".as_slice(),
        b"$bad\r\n",
        b"$4\r\nab",
        b"",
    ] {
        let mut client = Client::new(Cursor::new(data.to_vec()));
        let err = client.drain(1).context(Failed("point")).unwrap_err();
        assert!(fatal(&err));
    }
}

#[test]
fn replies_retain_frame_boundaries_and_unread_bytes() {
    let value = "x".repeat(10_000);
    let data = format!("+OK\r\n$10000\r\n{value}\r\n:5\r\n");
    let mut c = Client::new(Cursor::new(data.into_bytes()));
    c.drain(1).unwrap();
    c.reply(|r| {
        assert_eq!(r, Frame::Bulk(value.as_bytes()));
        Ok(())
    })
    .unwrap();
    c.reply(|r| {
        assert_eq!(r, Frame::Integer(5));
        Ok(())
    })
    .unwrap();
}
