use super::*;

#[test]
fn fragmented_inline_splits_quoted_binary_arguments_once_and_stops_at_lf() {
    let line = b"Set  key\tpre\"a\\x00\\xff\\n\\r\\t\\b\\a\\q\" '' 'it\\'s' \"\"\r\n";
    let mut parser = Inline::default();
    for n in 0..line.len() {
        assert_eq!(parser.parse(&line[..n]).unwrap(), None);
    }
    let wire = [line.as_slice(), b"PING\n"].concat();
    assert_eq!(parser.parse(&wire).unwrap(), Some(line.len()));
    let expected: &[&[u8]] = &[
        b"Set",
        b"key",
        b"prea\0\xff\n\r\t\x08\x07q",
        b"",
        b"it's",
        b"",
    ];
    assert_eq!(parser.args().tail(0).collect::<Vec<_>>(), expected);
}

#[test]
fn inline_bound_precedes_allocation_and_invalid_quotes_are_rejected() {
    let mut parser = Inline::default();
    let mut line = vec![b'x'; MAX_LINE + 1];
    assert!(parser.parse(&line).is_err());
    line.push(b'\n');
    assert!(parser.parse(&line).is_err());
    for line in [
        b"SET key 'x\n".as_slice(),
        b"SET key \"x\"tail\n",
        b"SET key a\0b\n",
    ] {
        assert!(parser.parse(line).is_err());
    }
    assert!(parser.data.capacity() < MAX_LINE);
}
