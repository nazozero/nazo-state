use nazo_state::{FixedClock, WriteStore};
type Db = WriteStore<Vec<u8>, Vec<u8>>;
type Insert = fn(&Db, Vec<u8>, Vec<u8>) -> std::io::Result<Option<Vec<u8>>>;

struct Backend(Db, Insert);

impl Backend {
    const RECOVERIES: &'static [&'static str] = &["live"];

    fn open(dir: &std::path::Path, shards: usize) -> Self {
        let store = Db::open_bytes_with_shards_and_clock(dir.join("live"), shards, FixedClock::new()).unwrap();
        let insert: Insert = match std::env::var("BYTE_PUT").as_deref() {
            Ok("bulk") => Db::insert_bytes,
            Ok("generic") => Db::insert,
            _ => panic!("BYTE_PUT must be generic or bulk"),
        };
        Self(store, insert)
    }
    fn put(&self, key: Vec<u8>, value: Vec<u8>) { (self.1)(&self.0, key, value).unwrap(); }
    fn expect(&self, key: Vec<u8>, expected: &[u8]) {
        self.0.read(&key, |v| assert_eq!(v.map(Vec::as_slice), Some(expected))).unwrap();
    }
    fn observe(&self, key: &[u8], id: u64) {
        self.0.read(key, |v| assert_eq!(u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap()), id)).unwrap();
    }
    fn save(&self) { self.0.written_prefix().unwrap().sync().unwrap(); }
    fn restore(_: &std::path::Path, _: usize) -> Self { unreachable!() }
    fn stats(&self) -> Vec<(&'static str, u64)> { vec![] }
    fn generations(_: &std::path::Path, _: usize) -> Vec<u64> { vec![] }
    fn drain(&self) {}
    fn close(self) { drop(self); }
}
