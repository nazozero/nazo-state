//! Public-API expiry/renewal check; build next to acceptance binaries.
use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use std::{thread, time::{Duration, Instant}};

enum Subject { Nazo(Store<u64, Vec<u8>>), Kevy(Kevy) }
impl Subject {
    fn seed(&self,key:u64) {
        let bytes=key.to_le_bytes();
        match self {
            Self::Nazo(s)=>{s.insert(key,bytes.to_vec());}
            Self::Kevy(s)=>{s.set(&bytes,&bytes).unwrap();}
        }
    }
    fn lease(&self,key:u64,end:Instant)->bool {
        match self {
            Self::Nazo(s)=>s.set_expiration(&key,Some(end)),
            Self::Kevy(s)=>s.expire(&key.to_le_bytes(),end.duration_since(Instant::now())).unwrap(),
        }
    }
    fn check(&self,key:u64,present:bool) {
        let bytes=key.to_le_bytes();
        let expect=present.then_some(bytes.as_slice());
        match self {
            Self::Nazo(s)=>s.read(&key,|v|assert_eq!(v.map(Vec::as_slice),expect)),
            Self::Kevy(s)=>s.get_with(&bytes,|v|assert_eq!(v,expect)).unwrap()
        }
    }
}
fn main() {
    for (name,e) in [
        ("nazo",Subject::Nazo(Store::with_shards(3,4))),
        ("kevy",Subject::Kevy(Kevy::open(Config::default().with_shards(4).with_ttl_reaper_manual()).unwrap())),
    ] {
        for k in 1..=3 {e.seed(k);}
        let start=Instant::now();
        let old=start+Duration::from_millis(100);
        let new=start+Duration::from_millis(300);
        assert!(e.lease(1,old));assert!(e.lease(2,old));assert!(e.lease(1,new));
        e.check(1,true);e.check(2,true);
        thread::sleep((old+Duration::from_millis(15)).saturating_duration_since(Instant::now()));
        e.check(1,true);e.check(2,false);e.check(3,true);
        assert!(!e.lease(2,new),"renewal must not revive an expired entry");
        thread::sleep((new+Duration::from_millis(15)).saturating_duration_since(Instant::now()));
        e.check(1,false);e.check(2,false);e.check(3,true);
        println!("{name} renewal crosses original deadline, expires at extension, never revives an already expired value; permanent sibling remains valid: pass");
    }
}
