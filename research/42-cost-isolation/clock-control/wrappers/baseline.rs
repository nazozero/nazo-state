// Research-only appended module scope. Production source above is unmodified.
// These statements mirror the baseline change/transaction before_publish and
// append encoding boundaries. No Store/WAL/ACK execution is claimed.
#[inline(never)]
pub fn research_encode_single(input: &crate::Input) -> io::Result<Vec<u8>> {
    let wall = SystemTime::now();
    let monotonic = Instant::now();
    let operation = encode_operation(&input.keys[0], &input.changes[0], wall, monotonic)?
        .expect("selected cells always change the key");
    postcard::to_stdvec(std::slice::from_ref(&operation)).map_err(codec_error)
}

#[inline(never)]
pub fn research_encode_transaction(input: &crate::Input) -> io::Result<Vec<u8>> {
    let wall = SystemTime::now();
    let monotonic = Instant::now();
    let mut operations = Vec::with_capacity(2);
    for (key, change) in input.keys.iter().zip(&input.changes) {
        if let Some(operation) = encode_operation(key, change, wall, monotonic)? {
            operations.push(operation);
        }
    }
    postcard::to_stdvec(operations.as_slice()).map_err(codec_error)
}
