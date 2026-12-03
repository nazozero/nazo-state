struct Backend(paired_kevy::Store);
impl Backend {
    fn observe(&self,key:&[u8],id:u64){self.0.get_with(key,|v|assert_eq!(u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap()),id)).unwrap();}
    const RECOVERIES: &'static [&'static str] = &["live"];
    fn open(dir:&std::path::Path,shards:usize) -> Self {
        let cfg=paired_kevy::Config::default().with_shards(shards).with_persist(dir.join("live"))
            .with_appendfsync(paired_kevy::AppendFsync::No).with_auto_aof_rewrite_disabled().with_ttl_reaper_manual();
        Self(paired_kevy::Store::open(cfg).unwrap())
    }
    fn put(&self,key:Vec<u8>,value:Vec<u8>) { assert!(self.0.set(&key,&value).unwrap()); }
    fn expect(&self,key:Vec<u8>,value:&[u8]) { self.0.get_with(&key,|got|assert_eq!(got,Some(value))).unwrap(); }
    fn restore(_: &std::path::Path, _:usize) -> Self { unreachable!() }
    fn stats(&self) -> Vec<(&'static str,u64)> { vec![] }
    fn generations(_: &std::path::Path,_:usize) -> Vec<u64> { vec![] }
    fn drain(&self) {}
    fn close(self) { drop(self); }
}
