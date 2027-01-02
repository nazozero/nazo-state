use super::*;

#[test]
fn partial_array_writes_own_exactly_the_unsent_frame() {
    struct Sink {
        result: io::Result<usize>,
        bytes: Vec<u8>,
    }
    impl Write for Sink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            unreachable!()
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
            let n = *self
                .result
                .as_ref()
                .map_err(|e| io::Error::from(e.kind()))?;
            self.bytes
                .extend(slices.iter().flat_map(|s| s.iter().copied()).take(n));
            Ok(self.bytes.len())
        }
    }

    let values: [Option<&[u8]>; 4] = [Some(b"abc"), None, Some(b""), Some(b"xyz")];
    let mut frame = Vec::new();
    resp::bulk_array(&mut frame, &values);
    let size = resp::array_size(&values).unwrap();
    assert_eq!(size, frame.len());

    for n in 1..=size {
        let mut sock = Sink {
            result: Ok(n),
            bytes: Vec::new(),
        };
        let mut pending = Vec::new();
        send_large_array(
            &mut sock,
            &mut pending,
            &values,
            size,
            resp_codec::RespVersion::Resp2,
        )
        .unwrap();
        assert_eq!(sock.bytes, &frame[..n]);
        assert_eq!(pending, &frame[n..]);
    }
    for error in [io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock] {
        let mut sock = Sink {
            result: Err(error.into()),
            bytes: Vec::new(),
        };
        let mut pending = Vec::new();
        send_large_array(
            &mut sock,
            &mut pending,
            &values,
            size,
            resp_codec::RespVersion::Resp2,
        )
        .unwrap();
        assert!(sock.bytes.is_empty());
        assert_eq!(pending, frame);
    }
    for (result, expected) in [
        (Ok(0), io::ErrorKind::WriteZero),
        (
            Err(io::ErrorKind::BrokenPipe.into()),
            io::ErrorKind::BrokenPipe,
        ),
    ] {
        let mut sock = Sink {
            result,
            bytes: Vec::new(),
        };
        let mut pending = Vec::new();
        let err = send_large_array(
            &mut sock,
            &mut pending,
            &values,
            size,
            resp_codec::RespVersion::Resp2,
        )
        .unwrap_err();
        assert_eq!(err.kind(), expected);
        assert!(pending.is_empty());
    }
}

#[test]
fn partial_bulk_writes_preserve_the_queued_prefix_and_reply_order() {
    struct Sink(usize, Vec<u8>);
    impl Write for Sink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            unreachable!()
        }
        fn write_vectored(&mut self, src: &[io::IoSlice<'_>]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.1
                .extend(src.iter().flat_map(|v| v.iter()).copied().take(self.0));
            Ok(self.1.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let expected = b"+OK\r\n$3\r\na\0b\r\n";
    for n in 0..=expected.len() {
        let mut sink = Sink(n, Vec::new());
        let mut pending = b"+OK\r\n".to_vec();
        send_large_bulk(&mut sink, &mut pending, b"$3\r\n", b"a\0b").unwrap();
        assert_eq!(sink.1, expected[..n]);
        assert_eq!(pending, expected[n..]);
    }
}

#[test]
fn blocked_bulk_writes_preserve_the_idle_buffer_release_boundary() {
    struct Blocked;
    impl Write for Blocked {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    // Compare with the original header/value/terminator growth sequence.
    // A capacity above RETAIN_BUFFER is freed when the connection drains.
    for width in [
        RETAIN_BUFFER / 2 - 32,
        RETAIN_BUFFER / 2,
        RETAIN_BUFFER * 3 / 4,
        RETAIN_BUFFER + 1,
    ] {
        let value = vec![33; width];
        let mut header = [0; 24];
        let header = resp::numeric_line(&mut header, b'$', width as i64);
        for capacity in [0, 64, RETAIN_BUFFER * 3 / 4] {
            let mut pending = Vec::with_capacity(capacity);
            pending.extend_from_slice(b"+OK\r\n");
            let mut previous = Vec::with_capacity(capacity);
            previous.extend_from_slice(&pending);
            for part in [header, &value, b"\r\n".as_slice()] {
                previous.extend_from_slice(part);
            }
            send_large_bulk(
                Blocked,
                &mut pending,
                resp::numeric_line(&mut [0; 24], b'$', value.len() as i64),
                &value,
            )
            .unwrap();
            assert_eq!(pending, previous);
            assert_eq!(
                pending.capacity() > RETAIN_BUFFER,
                previous.capacity() > RETAIN_BUFFER
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", feature = "search"))]
#[test]
fn wire_layout() {
    assert_eq!(
        (
            size_of::<super::WireReply>(),
            std::mem::align_of::<super::WireReply>()
        ),
        (40, 8)
    );
}
