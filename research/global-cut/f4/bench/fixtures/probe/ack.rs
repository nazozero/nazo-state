use kevy_embedded::{AppendFsync, Config, Store};
fn main() {
    let a:Vec<_>=std::env::args().collect();
    let cfg=Config::default().with_persist(&a[2]).with_shards(1).with_appendfsync(AppendFsync::No).with_auto_aof_rewrite_disabled().with_ttl_reaper_manual();
    let db=Store::open(cfg).unwrap();
    if a[1]=="verify" {
        println!("recovered={}",db.get_with(b"key",|v|v.map(|x| x[0]).unwrap_or(0)).unwrap());
        return;
    }
    db.set(b"key",&[1;64]).unwrap();db.fsync_aof().unwrap();
    eprintln!("START_WRITE");
    db.set(b"key",&[2;64]).unwrap();
    assert_eq!(db.get_with(b"key",|v|v.unwrap()[0]).unwrap(),2);
    eprintln!("SET_RETURNED");
    match a[1].as_str() {
        "set" => (),
        "tick" => {db.tick();},
        "fsync" => db.fsync_aof().unwrap(),
        x=>panic!("{x}"),
    }
    eprintln!("CALL_RETURNED");
    std::process::exit(0);
}
