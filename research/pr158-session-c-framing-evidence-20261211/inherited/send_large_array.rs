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
