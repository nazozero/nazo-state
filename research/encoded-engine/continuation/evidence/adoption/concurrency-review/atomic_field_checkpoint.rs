use nazo_state::{ByteStore, Change, DurableStore, TypedStore, WriteStore};
use std::{
    env, io,
    path::Path,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};

const OPS: u64 = 64;
fn number(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap())
}
fn add(bytes: &mut [u8]) {
    bytes.copy_from_slice(&(number(bytes) + 1).to_le_bytes());
}
fn check(value: &[u8], seq: u64, field: u64) {
    assert_eq!(value.len(), 80);
    assert_eq!(number(&value[..8]), seq);
    assert_eq!(number(&value[40..48]), field);
    assert!(value[8..40].iter().chain(&value[48..]).all(|&v| v == 0x5a));
}
macro_rules! read_final {
    ($db:expr) => {{
        let view = $db;
        view.read_many(&[&2, &1, &1, &3], |r| {
            check(r.get(0)?.unwrap(), OPS, 0);
            check(r.get(1)?.unwrap(), OPS, OPS);
            assert_eq!(r.get(1)?, r.get(2)?);
            assert!(r.get(3)?.is_none());
            Ok(())
        })
        .unwrap();
        let remaining = view.ttl(&1).unwrap().unwrap().unwrap();
        assert!(remaining > Duration::from_secs(3500) && remaining <= Duration::from_secs(3600));
    }};
}
macro_rules! run {
    ($view:expr, $cut:expr) => {{
        let view = $view;
        let until = Instant::now() + Duration::from_secs(3600);
        let mut value = vec![0x5a; 80];
        value[..8].fill(0);
        value[40..48].fill(0);
        for k in [1, 2] {
            view.set(&k, &value).unwrap();
        }
        assert!(view.expire(&1, Some(until)).unwrap());
        view.set(&3, &value).unwrap();
        assert!(view.expire(&3, Some(Instant::now())).unwrap());
        assert!(
            !view
                .update_field::<8>(&3, 40, |_| panic!("expired key callback"))
                .unwrap()
        );
        let reject = view.update_field::<8>(&1, 40, |x| {
            *x = u64::MAX.to_le_bytes();
            Err(io::Error::other("expected rollback"))
        });
        assert!(reject.is_err());
        let start = Barrier::new(4);
        let half = Barrier::new(4);
        thread::scope(|s| {
            let tx = s.spawn(|| {
                start.wait();
                for i in 0..OPS {
                    if i == OPS / 2 {
                        half.wait();
                    }
                    view.transaction([&2, &1], |[right, left]| {
                        let left = left.unwrap();
                        let mut l = left.value.to_vec();
                        let mut r = right.unwrap().value.to_vec();
                        assert_eq!(number(&l[..8]), i);
                        assert_eq!(number(&r[..8]), i);
                        add(&mut l[..8]);
                        add(&mut r[..8]);
                        Ok((
                            [Change::set(r), Change::until(l, left.expires_at.unwrap())],
                            (),
                        ))
                    })
                    .unwrap();
                }
            });
            let fields = s.spawn(|| {
                start.wait();
                for i in 0..OPS {
                    if i == OPS / 2 {
                        half.wait();
                    }
                    assert!(
                        view.update_field::<8>(&1, 40, |x| {
                            add(x);
                            Ok(())
                        })
                        .unwrap()
                    );
                }
            });
            let observe = s.spawn(|| {
                start.wait();
                for i in 0..OPS * 4 {
                    if i == OPS * 2 {
                        half.wait();
                    }
                    view.read_many(&[&1, &2, &1, &3], |r| {
                        let l = r.get(0)?.unwrap();
                        let rr = r.get(1)?.unwrap();
                        assert_eq!(number(&l[..8]), number(&rr[..8]));
                        assert_eq!(r.get(0)?, r.get(2)?);
                        assert!(r.get(3)?.is_none());
                        Ok(())
                    })
                    .unwrap();
                }
            });
            start.wait();
            for i in 0..8 {
                if i == 4 {
                    half.wait();
                }
                ($cut)();
                thread::yield_now();
            }
            tx.join().unwrap();
            fields.join().unwrap();
            observe.join().unwrap();
        });
        read_final!(&view);
    }};
}
macro_rules! durable {
    ($ty:ty, $dir:expr, $s:expr, $sync:expr) => {{
        let db = Arc::new(<$ty>::open_with_shards(&$dir, $s).unwrap());
        run!(db.typed::<u64, Vec<u8>>(), || db.checkpoint().unwrap());
        ($sync)(&db);
        drop(db);
        let reopened = Arc::new(<$ty>::open_with_shards(&$dir, $s).unwrap());
        read_final!(reopened.typed::<u64, Vec<u8>>());
    }};
}
fn main() {
    let root = env::args().nth(1).unwrap();
    for iteration in 0..3 {
        for shards in [1, 16] {
            run!(
                TypedStore::<u64, Vec<u8>>::from_bytes(Arc::new(ByteStore::new(shards))),
                || ()
            );
            println!("iteration={iteration} shards={shards} backend=Memory ok");
            for mode in ["Write", "Sync"] {
                let dir = Path::new(&root).join(format!("{iteration}-{shards}-{mode}"));
                if mode == "Write" {
                    durable!(WriteStore, dir, shards, |db: &WriteStore| db
                        .sync()
                        .unwrap());
                } else {
                    durable!(DurableStore, dir, shards, |_: &DurableStore| ());
                }
                println!("iteration={iteration} shards={shards} backend={mode} ok");
            }
        }
    }
}
