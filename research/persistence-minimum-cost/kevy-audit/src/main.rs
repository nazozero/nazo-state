use kevy_embedded::{AppendFsync, Config, Store};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = args[1].as_str();
    let dir = std::path::Path::new(&args[2]);
    let arm = dir.join("arm");
    if !mode.starts_with("recover") {
        std::fs::create_dir_all(dir).unwrap();
        let _ = std::fs::remove_file(&arm);
    }
    let shards = if mode.ends_with("single") { 1 } else { 2 };
    let store = Store::open(Config::default().with_shards(shards).with_persist(dir)
        .with_appendfsync(AppendFsync::Always).with_ttl_reaper_manual()).unwrap();
    if mode == "error" {
        store.set(b"k", b"old").unwrap();
        std::fs::write(&arm, b"armed").unwrap();
        let result = store.set(b"k", b"new");
        println!("set_result={result:?}");
        println!("visible={:?}", store.get(b"k").unwrap());
    } else if mode == "crosscrash" || mode == "crash_single" {
        for i in 0..128 {
            store.set(format!("k{i}").as_bytes(), b"old").unwrap();
        }
        std::fs::write(&arm, b"armed").unwrap();
        if mode == "crash_single" {
            store.atomic(|tx| {
                for i in 0..128 { tx.set(format!("k{i}").as_bytes(), b"new"); }
                Ok(())
            }).unwrap();
        } else {
            store.atomic_all_shards(|tx| {
                for i in 0..128 { tx.set(format!("k{i}").as_bytes(), b"new"); }
                Ok(())
            }).unwrap();
        }
        panic!("crash hook did not run");
    } else if mode.starts_with("recover") {
        let mut old = 0;
        let mut new = 0;
        for i in 0..128 {
            match store.get(format!("k{i}").as_bytes()).unwrap().as_deref() {
                Some(b"old") => old += 1,
                Some(b"new") => new += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
        println!("recovered_old={old} recovered_new={new} total=128");
    } else { panic!("unknown mode"); }
}
