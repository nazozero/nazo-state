//! Reproduce two API boundary observations; this is not a speed benchmark.
use kevy_embedded::{Config, KevyError, Store};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn main() {
    let single = Store::open(Config::default().with_ttl_reaper_manual()).unwrap();
    single.set(b"key", b"before").unwrap();
    let rejected = single.atomic::<()>(|tx| {
        tx.set(b"key", b"rejected");
        Err(KevyError::InvalidInput("intentional rejection".into()))
    });
    assert!(rejected.is_err());
    let after_err = single.get(b"key").unwrap().unwrap();
    println!(
        "Err rollback value: {}",
        String::from_utf8_lossy(&after_err)
    );
    assert_eq!(after_err, b"before");

    let panic_result = catch_unwind(AssertUnwindSafe(|| {
        single.atomic::<()>(|tx| {
            tx.set(b"key", b"panic-write");
            panic!("intentional research panic");
        })
    }));
    assert!(panic_result.is_err());
    let after_panic = single.get(b"key").unwrap().unwrap();
    println!(
        "Unwound closure value: {}",
        String::from_utf8_lossy(&after_panic)
    );

    let sharded = Store::open(Config::default().with_shards(8).with_ttl_reaper_manual()).unwrap();
    let mut mismatched = 0;
    for n in 0..64 {
        let key = format!("key-{n}");
        sharded
            .atomic(|tx| {
                tx.set(key.as_bytes(), b"atomic-write");
                Ok(())
            })
            .unwrap();
        if sharded.get(key.as_bytes()).unwrap().is_none() {
            mismatched += 1;
        }
    }
    println!("atomic() writes invisible through routed GET with 8 shards: {mismatched}/64");

    let all = Store::open(Config::default().with_shards(8).with_ttl_reaper_manual()).unwrap();
    all.atomic_all_shards(|tx| {
        for n in 0..64 {
            tx.set(format!("key-{n}").as_bytes(), b"all-write");
        }
        Ok(())
    })
    .unwrap();
    for n in 0..64 {
        assert_eq!(
            all.get(format!("key-{n}").as_bytes()).unwrap().as_deref(),
            Some(b"all-write".as_slice())
        );
    }
    println!("atomic_all_shards() writes visible through routed GET: 64/64");
}
