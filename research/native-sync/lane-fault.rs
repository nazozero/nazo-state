use nazo_state::{Change, DurableStore};
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};

type Store = DurableStore<u32, u32>;

fn sizes(path: &Path) -> [u64; 4] {
    std::array::from_fn(|lane| {
        fs::metadata(path.join(format!("lane-{lane}/state.wal")))
            .unwrap()
            .len()
    })
}

fn pair(store: &Store, path: &Path) -> [u32; 2] {
    // Discover the actual per-open safe-hash group from which WAL grows.
    let mut first = None;
    for key in 0..128 {
        let before = sizes(path);
        store.insert(key, 0).unwrap();
        let after = sizes(path);
        let lane = (0..4).find(|&i| before[i] != after[i]).unwrap();
        if let Some((k, a)) = first {
            if a != lane {
                fs::write(path.join("pair"), format!("{k} {key} {a} {lane}\n")).unwrap();
                return [k, key];
            }
        } else {
            first = Some((key, lane));
        }
    }
    panic!("could not obtain keys for two distinct lanes");
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().unwrap());
    let phase = args.next().unwrap();
    let store = Store::open_partitioned_with_shards(&path, 256)?;
    if phase == "read" {
        let meta = fs::read_to_string(path.join("pair"))?;
        let keys = meta
            .split_whitespace()
            .map(|i| i.parse::<u32>().unwrap())
            .collect::<Vec<_>>();
        assert_ne!(keys[2], keys[3]);
        let values =
            [keys[0], keys[1]].map(|key| store.read(&key, |v| v.copied()).unwrap().unwrap());
        println!("{} {}", values[0], values[1]);
        return Ok(());
    }
    let keys = pair(&store, &path);
    store.checkpoint()?;
    if phase == "dependency" {
        let old = sizes(&path);
        store.insert(keys[0], 1)?;
        let after_a = sizes(&path);
        store.transaction([keys[1], keys[0]], |values| {
            let observed = *values[1].as_ref().unwrap().value;
            assert_eq!(observed, 1);
            ([Change::set(observed + 1), Change::Keep], ())
        })?;
        let after_b = sizes(&path);
        let a = (0..4).find(|&i| old[i] != after_a[i]).unwrap();
        let b = (0..4).find(|&i| after_a[i] != after_b[i]).unwrap();
        assert_ne!(a, b);
        fs::write(
            path.join("event"),
            format!("dependent ACK in WAL {b} after predecessor WAL {a}\n"),
        )?;
        loop {
            thread::park();
        }
    }
    let at_checkpoint = phase == "root" || phase == "lane2";
    if !at_checkpoint {
        fs::write(path.join("armed"), b"")?;
    }
    let mutation = store.transaction(keys, |values| {
        assert!(
            values
                .iter()
                .all(|v| v.as_ref().is_some_and(|v| *v.value == 0))
        );
        ([Change::set(1), Change::set(1)], ())
    });
    if phase == "eio" {
        assert_eq!(mutation.unwrap_err().raw_os_error(), Some(5));
        assert!(
            store
                .read(&keys[0], |_| panic!("poison admitted reader"))
                .is_err()
        );
        assert!(store.insert(keys[1], 2).is_err());
        println!("EIO fail-stop");
        return Ok(());
    }
    mutation?;
    if at_checkpoint {
        fs::write(path.join("armed"), b"")?;
        store.checkpoint()?;
        panic!("checkpoint was not intercepted");
    }
    assert_eq!(phase, "ack");
    fs::write(path.join("event"), "ack\n")?;
    loop {
        thread::park();
    }
}
