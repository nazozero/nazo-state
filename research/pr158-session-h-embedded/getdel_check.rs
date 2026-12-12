// Link once per actual server-selected core rlib, outside the timing driver.
use nazo_state::{
    ByteStore, DurableStore, WriteStore,
    native::{Native, NativeBackend},
};
use std::{
    io::{self, Write},
    path::Path,
    sync::Barrier,
};

const K: &[u8] = b"\0k\xff";

fn memory() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let mut hits = vec![0; 1024];
    let barrier = Barrier::new(4);
    std::thread::scope(|scope| {
        let tasks: Vec<_> = (0..4)
            .map(|who| {
                let barrier = &barrier;
                let db = &db;
                scope.spawn(move || {
                    let mut won = Vec::new();
                    for i in 0..1024 {
                        let len = [0, 8, 64, 81, 1024, 16384][i % 6];
                        if i % 4 == who {
                            db.set(K, &vec![i as u8; len]).unwrap();
                        }
                        barrier.wait();
                        if let Some(v) = db.getdel(K).unwrap() {
                            assert_eq!(v.len(), len);
                            assert!(v.iter().all(|b| *b == i as u8));
                            won.push(i);
                        }
                        barrier.wait();
                    }
                    won
                })
            })
            .collect();
        for task in tasks {
            for i in task.join().unwrap() {
                hits[i] += 1;
            }
        }
    });
    assert!(hits.iter().all(|&v| v == 1));
    assert_eq!(store.memory_usage().keys, 0);
    assert_eq!(store.memory_usage().payload_bytes, 0);
    for len in [0, 3, 16, 127, 65537] {
        let k = vec![2; len];
        store.set(&k, b"before");
        let old = store.memory_usage();
        let mut calls = 0;
        let rejected = store.try_take(&k, |v| {
            calls += 1;
            assert_eq!(v, b"before");
            Err(17)
        });
        assert_eq!(rejected, Err(17));
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store.try_take::<()>(&k, |_| {
                calls += 1;
                panic!("in validator")
            })
        }));
        std::panic::set_hook(previous);
        assert!(panicked.is_err());
        assert_eq!(calls, 2);
        assert_eq!(store.memory_usage().payload_bytes, old.payload_bytes);
        assert_eq!(store.memory_usage().keys, old.keys);
        let bytes = db.getdel(&k)?.unwrap();
        assert_eq!(bytes, b"before");
        assert!(bytes.capacity() < 65537);
        assert_eq!(store.memory_usage().keys, 0);
    }
    println!(
        "memory: 1024 rounds, 4 concurrent consumers, one winner each; 5 reject + panic + release controls passed"
    );
    Ok(())
}

fn write<B: NativeBackend>(db: Native<B>) -> io::Result<()> {
    db.set(K, &[255; 16384])?;
    assert!(db.expire(K, 3600)?);
    assert_eq!(db.hset(b"h", b"f", b"value")?, 1);
    Ok(())
}
fn remove<B: NativeBackend>(db: Native<B>) -> io::Result<()> {
    assert!(
        db.getdel(b"h")
            .unwrap_err()
            .to_string()
            .starts_with("WRONGTYPE")
    );
    assert_eq!(db.getdel(K)?.unwrap(), &[255; 16384]);
    assert!(db.getdel(K)?.is_none());
    db.set(b"witness", b"after")
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 1 {
        return memory();
    }
    let dir = Path::new(&args[2]);
    if args[1] == "verify" {
        let db = Native::new(DurableStore::open_with_shards(dir, 4)?);
        assert!(db.get(K)?.is_none());
        assert_eq!(db.get(b"witness")?.unwrap(), b"after");
        assert_eq!(db.hget(b"h", b"f")?.unwrap(), b"value");
        println!("reopen: deleted, witness and hash checked");
        return Ok(());
    }
    let (_w, _s) = match args[1].as_str() {
        "write" => {
            let store = WriteStore::open_with_shards(dir, 4)?;
            write(Native::new(&store))?;
            store.checkpoint()?;
            remove(Native::new(&store))?;
            store.sync()?;
            (Some(store), None)
        }
        "sync" => {
            let store = DurableStore::open_with_shards(dir, 4)?;
            write(Native::new(&store))?;
            store.checkpoint()?;
            remove(Native::new(&store))?;
            (None, Some(store))
        }
        _ => unreachable!(),
    };
    println!("ack");
    io::stdout().flush()?;
    loop {
        std::thread::park();
    }
}
