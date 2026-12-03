//! Public entry points of both persistence contracts must reject an incompatible directory.
#![cfg(all(feature = "persistence", feature = "async-persistence"))]

use nazo_state::{
    DurableStore,
    shard_persistence::{Config, Engine},
};
use std::{fs, path::PathBuf};

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn opening_the_other_format_never_hides_or_overwrites_either_store() {
    let root = Directory(
        std::env::temp_dir().join(format!("nazo-shard-format-test-{}", std::process::id())),
    );
    fs::create_dir(&root.0).unwrap();
    let legacy = root.0.join("legacy");
    let asynchronous = root.0.join("async");
    let config = Config {
        shards: 2,
        ..Config::default()
    };

    let old = DurableStore::<Vec<u8>, Vec<u8>>::open(&legacy).unwrap();
    old.insert(vec![1], vec![11]).unwrap();
    drop(old);
    assert!(Engine::open(&legacy, config.clone()).is_err());
    let old = DurableStore::<Vec<u8>, Vec<u8>>::open(&legacy).unwrap();
    assert_eq!(old.read(&[1][..], |v| v.cloned()).unwrap(), Some(vec![11]));

    let new = Engine::open(&asynchronous, config.clone()).unwrap();
    new.try_put(vec![1], vec![22]).unwrap();
    new.close().unwrap();
    assert!(DurableStore::<Vec<u8>, Vec<u8>>::open(&asynchronous).is_err());
    let new = Engine::open(&asynchronous, config).unwrap();
    assert_eq!(new.read(&[1], |v| v.map(<[u8]>::to_vec)), Some(vec![22]));
    new.close().unwrap();
}
