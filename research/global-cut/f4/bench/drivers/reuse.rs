include!("sealed_common.rs");
impl Backend {
    const RECOVERIES: &'static [&'static str] = &["live","archive"];
    fn after_write(&self,_:&[u8]){}
    fn save(&self) {
        let cut=self.db.save_checkpoint_with(self.dir.join("archive"),nazo_shard_persistence::CheckpointMode::ReuseSnapshot).unwrap();
        assert_eq!(cut.len(),self.shards);
    }
    fn restore(dir:&std::path::Path,shards:usize) -> Self {
        let db=Engine::restore_checkpoint(dir.join("archive"),dir.join("restored"),Self::config(shards)).unwrap();
        Self {db,dir:dir.into(),shards}
    }
}

