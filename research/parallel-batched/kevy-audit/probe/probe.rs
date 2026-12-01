use kevy_embedded::{AppendFsync, Config, Store};
use kevy_hash::KevyHash;
use std::io::Write;
use std::path::Path;

fn keys() -> [Vec<u8>; 2] {
    let mut found = [Vec::new(), Vec::new()];
    for i in 0..1000 {
        let k = format!("atomic-probe-key-{i}").into_bytes();
        let shard = (k.as_slice().kevy_hash() as usize) & 1;
        if found[shard].is_empty() { found[shard] = k; }
        if found.iter().all(|k| !k.is_empty()) { return found; }
    }
    panic!("failed to find two shards");
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = &args[1];
    let dir = Path::new(&args[2]);
    let config = Config::default()
        .with_persist(dir)
        .with_shards(2)
        .with_ttl_reaper_manual()
        .with_appendfsync(AppendFsync::Always);
    let store = Store::open(config).unwrap();
    let k = keys();
    match mode.as_str() {
        "init" => {
            for key in &k { store.set(key, b"0").unwrap(); }
            println!("initialized keys: {:?}, {:?}", String::from_utf8_lossy(&k[0]), String::from_utf8_lossy(&k[1]));
        }
        "txn" => {
            let armed = std::env::var("KEVY_PROBE_ARM").unwrap();
            std::fs::write(armed, b"armed").unwrap();
            println!("transaction starting; no ACK has been returned");
            std::io::stdout().flush().unwrap();
            store.atomic_all_shards(|tx| { tx.set(&k[0], b"1"); tx.set(&k[1], b"1"); Ok(()) }).unwrap();
            println!("transaction ACK");
        }
        "inspect" => {
            let a = store.get(&k[0]).unwrap().unwrap();
            let b = store.get(&k[1]).unwrap().unwrap();
            println!("recovered shard0={}, shard1={}",String::from_utf8_lossy(&a),String::from_utf8_lossy(&b));
            assert_eq!(a, b"1", "first shard should commit before injected crash");
            assert_eq!(b, b"0", "second shard should retain its pre-transaction state");
            println!("counterexample confirmed: cross-shard transaction partially recovered");
        }
        _ => panic!("unknown mode"),
    }
}
