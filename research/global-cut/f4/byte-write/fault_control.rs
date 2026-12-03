use nazo_state::WriteStore;
use std::{env,fs,path::Path};

fn main() {
    let dir=env::args().nth(1).unwrap();
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&dir,8).unwrap();
    db.insert(vec![8],vec![0;64]).unwrap();
    db.written_prefix().unwrap().sync().unwrap();
    let path=Path::new(&dir).join("state.wal");
    let before=fs::read(&path).unwrap();
    let arm=env::var("BYTE_FAULT_ARM").unwrap();
    fs::write(&arm,[]).unwrap();
    let result=db.insert_bytes(vec![8],vec![7;64]);
    let success=env::var("BYTE_FAULT_MODE").unwrap()=="short";
    assert_eq!(result.is_ok(),success);
    if !success {
        assert_eq!(result.unwrap_err().raw_os_error(),Some(if env::var("BYTE_FAULT_MODE").unwrap()=="space" {28} else {5}));
        assert!(db.insert_bytes(vec![9],vec![9]).is_err());
        assert!(db.written_prefix().is_err());
        let damaged=fs::read(&path).unwrap();
        assert_eq!(damaged.len(),before.len()+7);
        assert_eq!(before,&damaged[..before.len()]);
    }
    drop(db);
    fs::remove_file(arm).unwrap();
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&dir,8).unwrap();
    assert_eq!(db.read(&[8][..],|v| v.cloned()).unwrap(),Some(vec![if success {7} else {0};64]));
    assert!(db.read(&[9][..],|v|v.is_none()).unwrap());
    if !success {assert_eq!(before,fs::read(&path).unwrap());}
    println!("mode={} write_ok={success} reopened_verified=true",env::var("BYTE_FAULT_MODE").unwrap());
}
