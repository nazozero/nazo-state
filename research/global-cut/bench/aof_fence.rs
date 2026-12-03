include!("kevy_common.rs");
impl Backend {
    fn save(&self) { self.0.fsync_aof().unwrap(); }
}
