struct Backend(nazo_state::WriteStore<Vec<u8>,Vec<u8>>);
impl Backend {
    const RECOVERIES:&'static [&'static str]=&["live"];
    fn open(dir:&std::path::Path,shards:usize)->Self {
        Self(nazo_state::WriteStore::open_bytes_with_shards_and_clock(dir.join("live"),shards,nazo_state::FixedClock::new()).unwrap())
    }
    fn put(&self,key:Vec<u8>,value:Vec<u8>) { self.0.insert(key,value).unwrap(); }
    fn expect(&self,key:Vec<u8>,expected:&[u8]) { self.0.read(&key,|v|assert_eq!(v.map(Vec::as_slice),Some(expected))).unwrap(); }
    fn observe(&self,key:&[u8],id:u64) { self.0.read(&key.to_vec(),|v|assert_eq!(u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap()),id)).unwrap(); }
    fn save(&self) {self.0.written_prefix().unwrap().sync().unwrap();}
    fn restore(_: &std::path::Path,_:usize)->Self { unreachable!() }
    fn stats(&self)->Vec<(&'static str,u64)>{vec![]}
    fn generations(_: &std::path::Path,_:usize)->Vec<u64>{vec![]}
    fn drain(&self){}
    fn close(self){drop(self);}
}
