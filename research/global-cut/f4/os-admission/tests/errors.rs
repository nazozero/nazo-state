#[path = "../src/hybrid.rs"]
mod hybrid;
use std::{env, fs, path::PathBuf};

#[test]
#[ignore = "requires the controlled write failure installed by controls.sh"]
fn append_eio_poison_and_reopen() {
    let marker = PathBuf::from(env::var_os("FAIL_AOF_WRITE_MARKER").expect("run controls.sh"));
    let root = marker.parent().unwrap();
    for staged in [false, true] {
        let path = root.join(format!("fault-{staged}"));
        let db = hybrid::Shards::open(&path, 1, staged).unwrap();
        assert!(hybrid::Shards::open(&path, 1, staged).is_err());
        db.write(vec![0], Some(vec![1])).unwrap();
        db.barrier().unwrap();
        fs::write(&marker, []).unwrap();
        // In Stage the oversized record must bypass the mapped 4 MiB ring.
        let payload = if staged {
            vec![2; 5 * 1024 * 1024]
        } else {
            vec![2; 64]
        };
        let e = db.write(vec![0], Some(payload)).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(5));
        assert!(db.read(&[0], |_| panic!("callback after EIO")).is_err());
        assert!(db.write(vec![0], None).is_err());
        assert!(db.barrier().is_err());
        drop(db);
        fs::remove_file(&marker).unwrap();
        let reopened = hybrid::Shards::open(&path, 1, staged).unwrap();
        reopened
            .read(&[0], |v| assert_eq!(v, Some(&[1u8][..])))
            .unwrap();
    }
}
