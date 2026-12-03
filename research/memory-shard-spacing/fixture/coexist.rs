use nazo_state::{DurableStore,WriteStore};
use std::path::PathBuf;

mod driver {
    include!("panel.rs");
    pub fn memory() { main(); }
}

fn main() {
    let root=PathBuf::from(std::env::var_os("AUDIT_DIRECTORY").unwrap());
    let both=match std::env::var("AUDIT_NEIGHBOURS").unwrap().as_str() {
        "open" => true, "none" => false, _ => panic!("invalid arm"),
    };
    let handles=both.then(|| {
        let w=WriteStore::<u64,u64>::open_with_shards(root.join("write"),8).unwrap();
        let s=DurableStore::<u64,u64>::open_with_shards(root.join("sync"),8).unwrap();
        w.insert(17,101).unwrap();
        w.sync().unwrap();
        s.insert(17,202).unwrap();
        (w,s)
    });
    driver::memory();
    if let Some((w,s))=handles {
        assert_eq!(w.read(&17,|x|x.copied()).unwrap(),Some(101));
        assert_eq!(s.read(&17,|x|x.copied()).unwrap(),Some(202));
        drop((w,s));
        let w=WriteStore::<u64,u64>::open_with_shards(root.join("write"),8).unwrap();
        let s=DurableStore::<u64,u64>::open_with_shards(root.join("sync"),8).unwrap();
        assert_eq!(w.read(&17,|x|x.copied()).unwrap(),Some(101));
        assert_eq!(s.read(&17,|x|x.copied()).unwrap(),Some(202));
    }
}
