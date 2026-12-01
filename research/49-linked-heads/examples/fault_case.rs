//! Worker used by evidence/run_faults.py in separate Linux processes.
use linked_heads::{Change, Native};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::Path;

fn main() -> io::Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let path = Path::new(&args[2]);
    let keys: [u64; 3] = std::array::from_fn(|id| {
        (0u64..)
            .find(|key| {
                let mut hash = DefaultHasher::new();
                key.hash(&mut hash);
                hash.finish() % 3 == id as u64
            })
            .unwrap()
    });
    if args[1] == "init" {
        let store = Native::<u64, u64>::create(path, 3, 177)?;
        store.transaction(keys, |_| {
            ([Change::set(10), Change::set(20), Change::set(30)], ())
        })?;
        return Ok(());
    }
    let store = Native::<u64, u64>::open(path, 3, 177)?;
    if args[1] == "mutate" {
        std::fs::write(std::env::var_os("NZ_FAULT_ARM").unwrap(), b"armed")?;
        let error = store
            .transaction(keys, |_| {
                ([Change::set(100), Change::Delete, Change::set(300)], ())
            })
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EIO));
        assert!(
            store
                .read(&keys[0], |_| panic!("read bypassed poison"))
                .is_err()
        );
        assert!(
            store
                .transaction(keys, |_| -> ([_; 3], ()) {
                    panic!("transaction bypassed poison")
                })
                .is_err()
        );
        return Ok(());
    }
    let got = store.transaction(keys, |rows| {
        (
            [Change::Keep, Change::Keep, Change::Keep],
            rows.map(|row| row.map(|r| *r.value)),
        )
    })?;
    match args[1].as_str() {
        "old" => assert_eq!(got, [Some(10), Some(20), Some(30)]),
        "new" => assert_eq!(got, [Some(100), None, Some(300)]),
        _ => panic!("unknown mode"),
    }
    assert_eq!(std::fs::read_dir(path)?.count(), 4);
    Ok(())
}
