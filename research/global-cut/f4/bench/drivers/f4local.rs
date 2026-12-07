include!("sealed_common.rs");
impl Backend {
    const RECOVERIES: &'static [&'static str] = &["live"];
    fn after_write(&self,_:&[u8]){}
    fn save(&self) {
        for id in 0..self.shards { self.db.flush_shard(id).unwrap(); }
    }
    fn restore(_: &std::path::Path, _:usize) -> Self { unreachable!() }
}

