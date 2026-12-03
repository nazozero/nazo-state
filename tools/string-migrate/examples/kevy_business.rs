use nazo_migrate_native::{Result, kevy_session};
fn main() -> Result<()> {
    let action = std::env::args().nth(1).ok_or("missing action")?;
    kevy_session(|db| {
        match action.as_str() {
            "seed" => {
                db.set(b"\x00k\xff", b"\xff\x00v")?;
                db.set(b"empty", b"")?;
            }
            "verify" => {
                assert_eq!(db.get(b"\x00k\xff")?.as_deref(), Some(&b"new\xff"[..]));
                assert_eq!(db.get(b"post\x00")?.as_deref(), Some(&b"born\x00"[..]));
                assert!(db.get(b"empty")?.is_none());
            }
            _ => return Err("unknown action".into()),
        }
        Ok(())
    })
}
