use nazo_state::{Change, DurableStore};
use serde_json::json;
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};
type Store = DurableStore<u32, u32>;

fn open(path: &Path, mode: &str) -> io::Result<Store> {
    if mode == "plain" {
        Store::open_with_shards(path, 256)
    } else {
        assert_eq!(mode, "worker");
        Store::open_partitioned_with_shards(path, 256)
    }
}

fn lengths(path: &Path, files: &[String]) -> Vec<u64> {
    files
        .iter()
        .map(|p| fs::metadata(path.join(p)).unwrap().len())
        .collect()
}

fn changed(before: &[u64], after: &[u64]) -> usize {
    let ids: Vec<_> = (0..before.len())
        .filter(|&i| before[i] != after[i])
        .collect();
    assert_eq!(ids.len(), 1);
    ids[0]
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().unwrap());
    let mode = args.next().unwrap().into_string().unwrap();
    let phase = args.next().unwrap();
    let store = match open(&path, &mode) {
        Ok(db) => db,
        Err(e) if phase == "read" => {
            println!(
                "{}",
                json!({"ok":false,"kind":format!("{:?}",e.kind()),"error":e.to_string()})
            );
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let values = || [0, 1].map(|k| store.read(&k, |v| v.copied()).unwrap().unwrap());
    if phase == "read" {
        println!("{}", json!({"ok":true,"values":values()}));
        return Ok(());
    }
    if phase == "fork-base" {
        store.insert(0, 0)?;
        store.insert(1, 0)?;
        store.checkpoint()?;
        return Ok(());
    }
    if phase == "fork-old" {
        store.insert(0, 10)?;
        assert_eq!(values(), [10, 0]);
        return Ok(());
    }
    if phase == "fork-ack" {
        store.insert(0, 40)?;
        thread::scope(|s| {
            s.spawn(|| {
                store.transaction([1, 0], |entries| {
                    let a = *entries[1].as_ref().unwrap().value;
                    assert_eq!(a, 40);
                    ([Change::set(a + 1), Change::Keep], ())
                })
            })
            .join()
            .unwrap()
        })?;
        assert_eq!(values(), [40, 41]);
        println!("ACK");
        use std::io::Write;
        io::stdout().flush()?;
        loop {
            thread::park();
        }
    }
    assert_eq!(phase, "write");
    let files: Vec<String> = if mode == "plain" {
        vec!["state.wal".into()]
    } else {
        (0..4).map(|i| format!("lane-{i}/state.wal")).collect()
    };
    store.insert(0, 0)?;
    store.insert(1, 0)?;
    store.checkpoint()?;
    let before = lengths(&path, &files);
    store.insert(0, 1)?;
    let after_a = lengths(&path, &files);
    thread::scope(|s| {
        s.spawn(|| {
            store.transaction([1, 0], |entries| {
                let a = *entries[1].as_ref().unwrap().value;
                assert_eq!(a, 1);
                ([Change::set(a + 1), Change::Keep], ())
            })
        })
        .join()
        .unwrap()
    })?;
    let after_b = lengths(&path, &files);
    assert_eq!(values(), [1, 2]);
    let a = changed(&before, &after_a);
    let b = changed(&after_a, &after_b);
    assert_eq!(a == b, mode == "plain");
    drop(store);
    println!(
        "{}",
        json!({"closed":true,"acks":2,"files":files,"before":before,"after_a":after_a,
           "after_b":after_b,"a_file":a,"b_file":b})
    );
    Ok(())
}
