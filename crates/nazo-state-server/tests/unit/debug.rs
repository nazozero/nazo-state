use super::*;

#[test]
fn rejected_reload_does_not_touch_conflicting_keys() -> io::Result<()> {
    let db = crate::Memory::new(1);
    db.configure_access(crate::test_engine::COUNT_ACCESSES)?;
    db.put(b"k", b"live", None)?;
    let before = db.key_memory(b"k").unwrap().frequency;
    let waiters = Waiters::default();
    let options = ReloadOptions {
        save: true,
        flush: false,
        merge: false,
    };
    let error = waiters.debugger.reload(&db, &waiters, options).unwrap_err();
    assert_eq!(error.to_string(), "duplicate snapshot key");
    assert_eq!(db.key_memory(b"k").unwrap().frequency, before);
    assert_eq!(db.get_owned(b"k").as_deref(), Some(b"live".as_slice()));
    Ok(())
}
