pub fn research_decode(bytes: &[u8]) -> Vec<(u64, Option<Vec<u8>>, Option<SystemTime>)> {
    let operations: Vec<Operation<u64, Vec<u8>>> = postcard::from_bytes(bytes).unwrap();
    operations
        .into_iter()
        .map(|op| match op {
            Operation::Put {
                key,
                value,
                expires_at,
            } => (key, Some(value), expires_at),
            Operation::Delete { key } => (key, None, None),
        })
        .collect()
}
