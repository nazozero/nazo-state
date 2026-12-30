use super::*;

#[test]
fn aggregate_headers_append_exact_protocol_counts() {
    use crate::resp_codec::RespVersion;
    let mut out = OK.to_vec();
    array(&mut out, 0);
    aggregate_header(&mut out, b'>', 3);
    map_header(&mut out, 50_000, RespVersion::Resp2);
    map_header(&mut out, 50_000, RespVersion::Resp3);
    assert_eq!(out, b"+OK\r\n*0\r\n>3\r\n*100000\r\n%50000\r\n");
}

#[test]
fn arrays_fit_their_exact_wire_capacity_including_a_queued_reply() {
    let value = vec![0xbb; 512 * 1024];
    let prefix = b"+OK\r\n";
    let bulk_len = b"$524288\r\n".len() + value.len() + 2;
    let size = prefix.len() + b"*5\r\n".len() + 4 * bulk_len + NIL.len();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(prefix);
    let allocation = out.as_ptr();
    let cap = out.capacity();
    bulk_array(
        &mut out,
        &[Some(&value), None, Some(&value), Some(&value), Some(&value)],
    );
    assert_eq!(out.len(), size);
    assert_eq!(out.capacity(), cap);
    assert_eq!(out.as_ptr(), allocation);
    assert!(out.starts_with(b"+OK\r\n*5\r\n$524288\r\n"));
    assert!(out.ends_with(b"\xbb\r\n"));
}

#[test]
fn decimal_lines_match_the_wire_format() {
    for n in [i64::MIN, -100, -1, 0, 9, 10, 99, 100, i64::MAX] {
        assert_eq!(
            numeric_line(&mut [0; 24], b':', n),
            format!(":{n}\r\n").as_bytes()
        );
    }
}

#[test]
fn length_errors_and_incomplete_headers_keep_their_precedence() {
    assert_eq!(header(b"$xx", 0, b'$'), Ok(None));
    assert_eq!(header(b"$xx\r", 0, b'$'), Ok(None));
    assert_eq!(header(b"$xx\rx", 0, b'$'), Err("bad header terminator"));
    assert_eq!(header(b"$xx\r\n", 0, b'$'), Err("invalid frame length"));
    assert_eq!(
        header(b"$99999999999999999\r\n", 0, b'$'),
        usize::try_from(99_999_999_999_999_999_u64)
            .map(|n| Some((n, 20)))
            .map_err(|_| "invalid frame length")
    );
    assert_eq!(
        header(b"$999999999999999999", 0, b'$'),
        Err("invalid frame length")
    );
}

#[test]
fn split_blank_line_is_only_recognized_between_commands() {
    let mut d = Decoder::default();
    assert!(matches!(d.parse(b"\r"), Ok(None)));
    assert!(matches!(d.parse(b"\r\n"), Ok(Some(Frame::EmptyLine(2)))));
    d.consumed(2);
    assert!(matches!(d.parse(b"\r\n*1\r\n"), Ok(None)));
    assert!(d.parse(b"\r\n*1\r\n\r\n").is_err());
}
