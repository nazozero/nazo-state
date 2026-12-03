struct Backend(nazo_epoch_image::ImageStore);

impl Backend {
    fn open(path: &std::path::Path, shards: usize) -> Self {
        Self(nazo_epoch_image::ImageStore::open(path, shards).unwrap())
    }

    fn put(&self, key: Vec<u8>, value: Vec<u8>) {
        self.0.insert(key, value);
    }

    fn expect(&self, key: Vec<u8>, value: &[u8]) {
        self.0.read(&key, |got| assert_eq!(got, Some(value)));
    }

    fn save(&self) {
        self.0.save().unwrap();
    }
}
