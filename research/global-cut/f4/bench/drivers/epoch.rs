struct Backend(nazo_epoch_image::ImageStore);
impl Backend {
    fn observe(&self,key:&[u8],id:u64){self.0.read(key,|v|assert_eq!(u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap()),id));}
    const RECOVERIES: &'static [&'static str] = &["live"];
    fn open(dir:&std::path::Path,shards:usize) -> Self {
        Self(nazo_epoch_image::ImageStore::open(dir.join("live"),shards).unwrap())
    }
    fn put(&self,key:Vec<u8>,value:Vec<u8>) { self.0.insert(key,value); }
    fn expect(&self,key:Vec<u8>,value:&[u8]) { self.0.read(&key,|v|assert_eq!(v,Some(value))); }
    fn save(&self) { self.0.save().unwrap(); }
    fn restore(_: &std::path::Path, _:usize) -> Self { unreachable!() }
    fn stats(&self) -> Vec<(&'static str,u64)> { vec![] }
    fn generations(_: &std::path::Path,_:usize) -> Vec<u64> { vec![] }
    fn drain(&self) {}
    fn close(self) { drop(self); }
}
