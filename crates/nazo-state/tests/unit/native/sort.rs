use super::*;
use crate::{ByteStore, native::Native};

#[test]
fn sort_limits_are_independent_of_set_order_policy() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    db.rpush(b"list", &[b"4", b"3", b"2", b"1"])?;
    db.sadd(b"set", &[b"4", b"3", b"2", b"1"])?;
    db.zadd_multiple(b"zset", &[(4., b"4"), (3., b"3"), (2., b"2"), (1., b"1")])?;
    for key in [b"list".as_slice(), b"set", b"zset"] {
        db.backend().transaction_scope(|read| {
            for canonical_set_order in [false, true] {
                let options = SortOptions {
                    canonical_set_order,
                    max_work: 3,
                    ..SortOptions::default()
                };
                let error = sort_changes(read, key, options, 0, true).err().unwrap();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
                assert!(error.to_string().contains("work budget"));
                let options = SortOptions {
                    canonical_set_order,
                    max_bytes: 32,
                    ..SortOptions::default()
                };
                let error = sort_changes(read, key, options, 0, true).err().unwrap();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
                assert!(error.to_string().contains("reply budget"));
                let result = sort_changes(
                    read,
                    key,
                    SortOptions {
                        canonical_set_order,
                        ..SortOptions::default()
                    },
                    0,
                    true,
                )?;
                assert_eq!(result.values?.len(), 4);
            }
            Ok((Vec::new(), ()))
        })?;
    }
    Ok(())
}
