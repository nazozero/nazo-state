// Research-only appended module scope. Production source above is unmodified.
#[inline(never)]
pub fn research_encode_single(input: &crate::Input) -> io::Result<Vec<u8>> {
    let operation = encode_operation(&input.keys[0], &input.changes[0], &mut read_clocks)?
        .expect("selected cells always change the key");
    postcard::to_stdvec(std::slice::from_ref(&operation)).map_err(codec_error)
}

#[inline(never)]
pub fn research_encode_transaction(input: &crate::Input) -> io::Result<Vec<u8>> {
    let operations = encode_transaction(&input.keys, &input.changes, read_clocks)?;
    postcard::to_stdvec(operations.as_slice()).map_err(codec_error)
}
