use nazo_shard_persistence::{Config, Engine};
use std::{fs, io, path::Path, thread};

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &dst)?;
        } else {
            fs::copy(entry.path(), dst)?;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let path = std::env::args_os().nth(1).unwrap();
    let root = Path::new(&path);
    fs::create_dir(root)?;
    let live = root.join("live");
    let image = root.join("selected");
    let config = Config {
        shards: 2,
        snapshot_wal_bytes: 256,
        ..Config::default()
    };
    let db = Engine::open(&live, config.clone())?;
    let key = |shard| {
        (0u64..)
            .map(|n| n.to_le_bytes().to_vec())
            .find(|k| db.shard_for(k) == shard)
            .unwrap()
    };
    let a = key(0);
    let b = key(1);
    let put = |key: &[u8], tag| db.try_put(key.to_vec(), vec![tag; 512]).unwrap();
    let read = |store: &Engine, key: &[u8]| store.read(key, |v| v.unwrap()[0]);
    put(&a, 0);
    put(&b, 0);
    for id in 0..2 {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while db.stats(id).snapshots == 0 {
            assert!(std::time::Instant::now() < deadline);
            thread::yield_now();
        }
        db.flush_shard(id)?;
    }
    // Both shards are idle at this point. Take A's valid, flushed image.
    copy_tree(&live, &image)?;
    put(&a, 1);
    let observed = read(&db, &a);
    assert_eq!(observed, 1);
    put(&b, observed);
    for id in 0..2 {
        db.flush_shard(id)?;
    }
    db.close()?;
    // Choose the now closed B shard as if it had been captured later than A.
    fs::rename(image.join("shard-1"), root.join("unselected-b"))?;
    copy_tree(&live.join("shard-1"), &image.join("shard-1"))?;
    let actual = Engine::open(&live, config.clone())?;
    assert_eq!((read(&actual, &a), read(&actual, &b)), (1, 1));
    actual.close()?;
    let selected = Engine::open(&image, config)?;
    let pair = (read(&selected, &a), read(&selected, &b));
    assert_eq!(pair, (0, 1));
    selected.close()?;
    println!(
        "valid_history=[[0,0],[1,0],[1,1]] closed_live=[1,1] local_prefix_splice=[{},{}] both_shards_rotated=true",
        pair.0, pair.1
    );
    Ok(())
}
