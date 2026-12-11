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
    let mut parts = Vec::with_capacity(1 + 3 * values.len());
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
