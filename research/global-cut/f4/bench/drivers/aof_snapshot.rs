include!("kevy_common.rs");
impl Backend {
    fn save(&self) { assert!(self.0.save_snapshot().unwrap()); }
}
