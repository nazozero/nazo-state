use nazo_migrate_native::{Result, open_snapshot};
use std::{
    fs,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[test]
fn rejects_a_real_kevy_snapshot_with_a_finite_deadline_without_emitting_rows() -> Result<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let folder = std::env::temp_dir().join(format!("nz-migrate-{}-{stamp}", std::process::id()));
    fs::create_dir(&folder)?;
    let outcome = (|| -> Result<()> {
        let store = open_snapshot(&folder)?;
        store.set(b"permanent", b"ok")?;
        store.set_with_ttl(b"finite", b"v", Duration::from_secs(300))?;
        assert!(store.save_snapshot()?);
        drop(store);
        let output = Command::new(env!("CARGO_BIN_EXE_nazo-migrate-native"))
            .args(["read", "kevy"])
            .arg(&folder)
            .output()?;
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr)?.contains("permanent strings"));
        Ok(())
    })();
    fs::remove_dir_all(folder)?;
    outcome
}
