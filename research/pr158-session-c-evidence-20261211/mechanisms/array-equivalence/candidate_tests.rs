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
    // Keep small reply directories within a bounded temporary stack budget.
    // Wider arrays retain the same heap-backed directory and send algorithm.
    let mut headers = smallvec::SmallVec::<[[u8; 24]; 8]>::with_capacity(values.len());
    headers.resize(values.len(), [0; 24]);
    let mut prefix = [0; 24];
    let mut parts = smallvec::SmallVec::<[IoSlice<'_>; 25]>::with_capacity(1 + 3 * values.len());
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            parts.push(IoSlice::new(resp::numeric_line(
                header,
                b'$',
                bytes.len() as i64,
            )));
            parts.push(IoSlice::new(bytes));
            parts.push(IoSlice::new(b"\r\n"));
        } else {
            parts.push(IoSlice::new(resp::nil(version)));
        }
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
        };
        let mut pending = Vec::new();
        send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
        assert_eq!(sock.bytes, &frame[..n]);
        assert_eq!(pending, &frame[n..]);
    }
    for error in [io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock] {
        let mut sock = Sink {
            result: Err(error.into()),
            bytes: Vec::new(),
        };
        let mut pending = Vec::new();
        send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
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
        let err = send_large_array(&mut sock, &mut pending, values, size, version).unwrap_err();
        assert_eq!(err.kind(), expected);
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

}
