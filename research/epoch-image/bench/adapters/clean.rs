struct Backend(nazo_state::DeltaStore<Vec<u8>, Vec<u8>>);

impl Backend {
    fn open(path: &std::path::Path, shards: usize) -> Self {
        Self(nazo_state::DeltaStore::open_binary_with_clock_and_dirty_limit(
            path, shards, nazo_state::FixedClock::new(), 128,
        ).unwrap())
    }

    fn put(&self, key: Vec<u8>, value: Vec<u8>) {
        self.0.insert(key, value);
    }

    fn expect(&self, key: Vec<u8>, value: &[u8]) {
        self.0.read(&key, |got| assert_eq!(got.map(Vec::as_slice), Some(value)));
    }

    fn save(&self) {
        #[cfg(bench_delta)]
        self.0.save_bytes_cutrelease().unwrap();
        #[cfg(not(bench_delta))]
        self.0.compact_bytes_cutrelease().unwrap();
    }
}
