//! Byte-oriented embedding fixture for the bounded native write contract.
use nazo_state::{ByteStore, MAX_WRITE_KEYS};
use std::error::Error;

fn pairs() -> Vec<(Vec<u8>, Vec<u8>)> {
    vec![
        (b"a".to_vec(), b"first".to_vec()),
        (b"b".to_vec(), b"second".to_vec()),
        (b"a".to_vec(), b"last".to_vec()),
    ]
}

fn keys() -> Vec<Vec<u8>> {
    vec![b"a".to_vec(), b"a".to_vec(), b"missing".to_vec()]
}

fn main() -> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_WRITE_KEYS, 64);
    let memory = ByteStore::new(4);
    memory.replace_many(pairs().iter().map(|(k, v)| (k.as_slice(), v.as_slice())))?;
    memory.read(b"a".as_slice(), |v| assert_eq!(v.unwrap(), b"last"));
    assert_eq!(memory.remove_many(keys())?, 1);
    #[cfg(feature = "persistence")]
    if let Some(path) = std::env::args_os().nth(1) {
        let sync = nazo_state::DurableStore::open(&path)?;
        sync.replace_many_owned(pairs())?;
        assert_eq!(sync.remove_many_owned(keys())?, 1);
        drop(sync);
        let reopened = nazo_state::DurableStore::open(path)?;
        reopened.read(b"a".as_slice(), |v| assert!(v.is_none()))?;
        reopened.read(b"b".as_slice(), |v| assert_eq!(v.unwrap(), b"second"))?;
    }
    Ok(())
}
