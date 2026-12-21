use super::script_rows;
use crate::session::Waiters;
use nazo_state::ByteStore;
use std::io;

#[test]
fn script_admission_does_not_translate_storage_errors() {
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    let message = "-ERR script key exceeds the configured value limit";
    let error = script_rows(&db, 0, &waiters, &[b"key"], |_| {
        Err(io::Error::other(message))
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(error.to_string(), message);
    let error = script_rows(&db, 0, &waiters, &[b"key"], |_| {
        Err(io::Error::from_raw_os_error(5))
    })
    .unwrap_err();
    assert_eq!(error.raw_os_error(), Some(5));
}
