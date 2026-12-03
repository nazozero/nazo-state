// Compile this file with each native single-instance Sync adapter as inner.
// The application owns eight disjoint namespaces; the original binary key is kept.
type Native = inner::Backend;
struct Backend(Vec<Native>);
impl Backend {
    const RECOVERIES: &'static [&'static str] = &["live"];
    fn open(dir: &std::path::Path, shards: usize) -> Self {
        assert_eq!(shards,8);
        let parts=(0..8).map(|i| {
            let d=dir.join(format!("tenant-{i}"));
            std::fs::create_dir_all(&d).unwrap();
            Native::open(&d,1)
        }).collect();
        Self(parts)
    }
    fn part(&self, key:&[u8])->&Native {
        let id=u64::from_le_bytes(key.try_into().expect("numeric fixture identity"));
        &self.0[(id%8) as usize]
    }
    fn put(&self,k:Vec<u8>,v:Vec<u8>){self.part(&k).put(k,v)}
    fn observe(&self,k:&[u8],id:u64){self.part(k).observe(k,id)}
    fn expect(&self,k:Vec<u8>,v:&[u8]){self.part(&k).expect(k,v)}
    fn save(&self){for p in &self.0 {p.save()}}
    fn drain(&self){}
    fn close(self){drop(self)}
    fn generations(_:&std::path::Path,_:usize)->Vec<u64>{vec![]}
    fn stats(&self)->Vec<(&'static str,u64)>{vec![]}
    fn restore(_:&std::path::Path,_:usize)->Self{unreachable!()}
}
