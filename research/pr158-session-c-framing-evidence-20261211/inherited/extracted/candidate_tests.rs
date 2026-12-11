#![allow(dead_code)]
use std::io::{self, Write};
#[path = "shared/limits.rs"] mod limits;
#[path = "shared/resp.rs"] mod resp;
mod resp_codec {
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RespVersion {
    #[default]
    Resp2,
    Resp3,
}
}
const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
fn send_large_array<V: AsRef<[u8]> + ?Sized>(
    mut socket: impl Write,
    pending: &mut Vec<u8>,
    values: &[Option<&V>],
    size: usize,
    version: resp_codec::RespVersion,
) -> io::Result<()> {
    use std::io::IoSlice;

    debug_assert!(pending.is_empty());
    let mut headers = vec![[0; 24]; values.len()];
    let mut prefix = [0; 24];
    let mut parts = Vec::with_capacity(1 + 2 * values.len() + usize::from(!values.is_empty()));
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    // Join each interior bulk terminator to the next header. Payload slices
    // remain borrowed, and only the final bulk needs its own terminator slice.
    let mut previous_bulk = false;
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            let mut start =
                header.len() - resp::numeric_line(header, b'$', bytes.len() as i64).len();
            if previous_bulk {
                // Preflight bounds lengths to MAX_BULK, leaving at least two
                // bytes before the numeric header in its existing slot.
                start -= 2;
                header[start..start + 2].copy_from_slice(b"\r\n");
            }
            parts.push(IoSlice::new(&header[start..]));
            parts.push(IoSlice::new(bytes));
            previous_bulk = true;
        } else {
            let nil: &[u8] = match (previous_bulk, version) {
                (true, resp_codec::RespVersion::Resp2) => b"\r\n$-1\r\n",
                (true, resp_codec::RespVersion::Resp3) => b"\r\n_\r\n",
                (false, _) => resp::nil(version),
            };
            parts.push(IoSlice::new(nil));
            previous_bulk = false;
        }
    }
    if previous_bulk {
        parts.push(IoSlice::new(b"\r\n"));
    }
    let sent = match socket.write_vectored(&parts) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(n) => n,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    if sent < size {
        pending.reserve(size - sent);
        let mut rest = parts.as_mut_slice();
        IoSlice::advance_slices(&mut rest, sent);
        for part in rest {
            pending.extend_from_slice(part);
        }
    }
    Ok(())
}
#[cfg(test)] mod array_oracles {
use super::*;
fn check_partial_array_writes(values: &[Option<&[u8]>], version: resp_codec::RespVersion) {
    struct Sink {
        result: io::Result<usize>,
        calls: usize,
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
            self.calls += 1;
            let n = *self
                .result
                .as_ref()
                .map_err(|e| io::Error::from(e.kind()))?;
            self.bytes
                .extend(slices.iter().flat_map(|s| s.iter().copied()).take(n));
            Ok(self.bytes.len())
        }
    }

    let mut frame = Vec::new();
    let size = match version {
        resp_codec::RespVersion::Resp2 => {
            resp::bulk_array(&mut frame, values);
            resp::array_size(values).unwrap()
        }
        resp_codec::RespVersion::Resp3 => {
            resp::bulk_array_version(&mut frame, values, version);
            resp::array_size_version(values, version).unwrap()
        }
    };
    assert_eq!(size, frame.len());

    for n in 1..=size {
        let mut sock = Sink {
            result: Ok(n),
            bytes: Vec::new(),
            calls: 0,
        };
        let mut pending = Vec::new();
        send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
        assert_eq!(sock.calls, 1);
        assert_eq!(sock.bytes, &frame[..n]);
        assert_eq!(pending, &frame[n..]);
    }
    for error in [io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock] {
        let mut sock = Sink {
            result: Err(error.into()),
            bytes: Vec::new(),
            calls: 0,
        };
        let mut pending = Vec::new();
        send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
        assert_eq!(sock.calls, 1);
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
            calls: 0,
        };
        let mut pending = Vec::new();
        let err = send_large_array(&mut sock, &mut pending, values, size, version).unwrap_err();
        assert_eq!(err.kind(), expected);
        assert_eq!(sock.calls, 1);
        assert!(sock.bytes.is_empty());
        assert!(pending.is_empty());
    }
}

#[test]
fn partial_array_writes_own_exactly_the_unsent_frame() {
    let values: [Option<&[u8]>; 4] = [Some(b"abc"), None, Some(b""), Some(b"xyz")];
    check_partial_array_writes(&values, resp_codec::RespVersion::Resp2);
}

#[test]
fn partial_array_writes_preserve_protocols_across_inline_directory_limit() {
    use resp_codec::RespVersion::{Resp2, Resp3};

    for count in [8, 9] {
        let dense = vec![Some(b"a\0\r\n".as_slice()); count];
        let mixed: Vec<_> = (0..count)
            .map(|index| match index % 3 {
                0 => Some(b"a\0\r\n".as_slice()),
                1 => None,
                _ => Some(b"".as_slice()),
            })
            .collect();
        let missing = vec![None; count];
        for version in [Resp2, Resp3] {
            // Dense arrays fill every I/O slot on either side of the
            // inline limit. Missing and empty values exercise different
            // frame shapes and both protocol versions' null encodings.
            for values in [&dense, &mixed, &missing] {
                check_partial_array_writes(values, version);
            }
        }
    }
}

#[test]
fn partial_array_writes_preserve_adjacent_framing() {
    use resp_codec::RespVersion::{Resp2, Resp3};

    // Every ordering of null, empty and binary payloads up to length five
    // exercises all adjacent framing transitions and either possible tail.
    for count in 0..=5 {
        for mut pattern in 0..3_usize.pow(count) {
            let values: Vec<_> = (0..count)
                .map(|_| {
                    let value = match pattern % 3 {
                        0 => None,
                        1 => Some(b"".as_slice()),
                        _ => Some(b"\0\r\n$*_".as_slice()),
                    };
                    pattern /= 3;
                    value
                })
                .collect();
            for version in [Resp2, Resp3] {
                check_partial_array_writes(&values, version);
            }
        }
    }
}

#[test]
fn partial_array_writes_preserve_frames_with_limited_iovec_writes() {
    use resp_codec::RespVersion::{Resp2, Resp3};

    struct LimitedSink {
        iov_limit: usize,
        byte_limit: usize,
        calls: usize,
        bytes: Vec<u8>,
    }
    impl Write for LimitedSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            unreachable!()
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
            self.calls += 1;
            // Count even empty payload slices against the iovec limit. The
            // accepted prefix can also stop partway through an offered slice.
            let n = slices
                .iter()
                .take(self.iov_limit)
                .map(|slice| slice.len())
                .sum::<usize>()
                .min(self.byte_limit);
            self.bytes.extend(
                slices
                    .iter()
                    .flat_map(|slice| slice.iter().copied())
                    .take(n),
            );
            Ok(n)
        }
    }

    const VALUE: [u8; 128] = [0xa5; 128];
    for count in [1, 340, 341, 342, 400, 511, 512] {
        let dense = vec![Some(VALUE.as_slice()); count];
        let empty = vec![Some(b"".as_slice()); count];
        let mixed: Vec<_> = (0..count)
            .map(|index| match index % 3 {
                0 => Some(VALUE.as_slice()),
                1 => None,
                _ => Some(b"".as_slice()),
            })
            .collect();
        let missing = vec![None; count];
        for values in [&dense, &empty, &mixed, &missing] {
            for version in [Resp2, Resp3] {
                let mut frame = Vec::new();
                resp::bulk_array_version(&mut frame, values, version);
                let size = resp::array_size_version(values, version).unwrap();
                assert_eq!(size, frame.len());
                for iov_limit in [1, 2, 3, 4, 1023, 1024, 1025] {
                    for byte_limit in [1, size / 2, size - 1, usize::MAX] {
                        let mut sock = LimitedSink {
                            iov_limit,
                            byte_limit,
                            calls: 0,
                            bytes: Vec::new(),
                        };
                        let mut pending = Vec::new();
                        send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
                        let sent = sock.bytes.len();
                        assert_eq!(sock.calls, 1);
                        assert_eq!(sock.bytes, frame[..sent]);
                        assert_eq!(pending, frame[sent..]);
                    }
                }
            }
        }
    }
}

}
