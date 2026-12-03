struct Backend(nazo_state::WriteStore<Vec<u8>, Vec<u8>>);

impl Backend {
    fn open(path: &std::path::Path, shards: usize) -> Self {
        Self(nazo_state::WriteStore::open_bytes_with_shards_and_clock(
            path, shards, nazo_state::FixedClock::new(),
        ).unwrap())
    }

    fn put(&self, key: Vec<u8>, value: Vec<u8>) {
        self.0.insert(key, value).unwrap();
    }

    fn expect(&self, key: Vec<u8>, value: &[u8]) {
        self.0.read(&key, |got| assert_eq!(got.map(Vec::as_slice), Some(value))).unwrap();
    }

    fn save(&self) {
        self.0.written_prefix().unwrap().sync().unwrap();
    }
}
