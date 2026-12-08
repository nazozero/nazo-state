//! Measure the total live PSS while typed writers wait for the same ordinary-WAL shard.
use nazo_state::{Codec, OwnedBytes, PersistentStore, WriteStore};
use std::{io, path::Path, sync::{Arc, Barrier, atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};

struct Gates { ready: Barrier, release: Barrier, returned: AtomicUsize }
struct Enc<const N:usize> { byte: u8, gates: Arc<Gates> }
impl<const N:usize> Codec for Enc<N> {
    type Encoded<'a>=[u8;N];
    type View<'a>=&'a [u8];
    fn encode(&self)->io::Result<[u8;N]> { Ok([self.byte;N]) }
    fn into_encoded(self)->io::Result<impl OwnedBytes> {
        let bytes=[self.byte;N];
        std::hint::black_box(&bytes);
        self.gates.ready.wait();
        self.gates.release.wait();
        self.gates.returned.fetch_add(1,Ordering::Release);
        Ok(bytes)
    }
    fn decode(b:&[u8])->io::Result<&[u8]> { Ok(b) }
}
fn pss()->usize {
    let data=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    data.lines().find_map(|l|l.strip_prefix("Pss:")).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}
fn sleeping_writers()->usize {
    std::fs::read_dir("/proc/self/task").unwrap().filter_map(Result::ok).map(|e|e.path())
        .filter(|p|std::fs::read_to_string(p.join("comm")).is_ok_and(|s|s.starts_with("typed-writer")))
        .filter(|p|std::fs::read_to_string(p.join("stat")).is_ok_and(|s|s.split_once(") ").is_some_and(|(_,tail)|tail.starts_with("S "))))
        .count()
}
fn run<const N:usize>(path:&Path, threads:usize, key_len:usize) {
    let key=vec![0x5a;key_len];
    drop(WriteStore::open_with_shards(path,16).unwrap());
    let db=Arc::new(PersistentStore::<true>::open_with_shards(path,16).unwrap());
    db.put(&key,b"initial",None).unwrap();
    let typed=db.typed::<[u8],Enc<N>>();
    let gates=Arc::new(Gates { ready:Barrier::new(threads+1), release:Barrier::new(threads+1), returned:0.into() });
    let (ready,waiting)=std::thread::scope(|scope|{
        let mut handles=Vec::new();
        let snapshots=db.read(&key,|v|{
            assert_eq!(v,Some(b"initial".as_slice()));
            for i in 0..threads {
                let key=key.as_slice();
                let typed=&typed;
                let gates=gates.clone();
                handles.push(std::thread::Builder::new().name(format!("typed-writer{i}")).stack_size(16<<20).spawn_scoped(scope,move||{
                    typed.set_owned(key, Enc {byte:i as u8,gates}).unwrap()
                }).unwrap());
            }
            gates.ready.wait();
            let ready=pss();
            gates.release.wait();
            let end=Instant::now()+Duration::from_secs(15);
            while gates.returned.load(Ordering::Acquire)!=threads || sleeping_writers()!=threads {
                assert!(Instant::now()<end,"writers never all parked after encoding");
                std::thread::sleep(Duration::from_millis(1));
            }
            (ready,pss())
        }).unwrap();
        for handle in handles {handle.join().unwrap();}
        snapshots
    });
    let live=db.read(&key,|v| {
        let b=v.unwrap();assert_eq!(b.len(),N);assert!(b.iter().all(|x|*x==b[0]));
        assert!((b[0] as usize)<threads);b[0]
    }).unwrap();
    drop(typed);drop(db);
    let reopened=WriteStore::open_with_shards(path,4).unwrap();
    reopened.read(&key,|v| {let b=v.unwrap();assert_eq!(b.len(),N);assert!(b.iter().all(|x|*x==live));}).unwrap();
    println!("{N},{key_len},{threads},{ready},{waiting},{}",waiting as i64-ready as i64);
}
fn main(){
    let a:Vec<_>=std::env::args().collect();
    let p=Path::new(&a[1]);let t=a[3].parse().unwrap();let key_len=a[4].parse().unwrap();
    match a[2].as_str() {"8"=>run::<8>(p,t,key_len),"16384"=>run::<16384>(p,t,key_len),"262144"=>run::<262144>(p,t,key_len),_=>panic!("width")}
}
