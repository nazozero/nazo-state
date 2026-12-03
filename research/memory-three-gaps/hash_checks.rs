use std::sync::atomic::{AtomicUsize,Ordering};
use std::sync::Arc;
use nazo_state::Store;
mod prefix { include!("typed.rs");
    pub fn make<K>(base:RandomState)->impl BuildHasher {LengthSeed::<K>::new(base)}
    pub fn store<K:Hash+Eq,V>(base:RandomState)->nazo_state::Store<K,V,impl BuildHasher>{nazo_state::Store::with_hasher_and_shards(0,8,LengthSeed::<K>::new(base))}
}
use std::hash::{BuildHasher,RandomState,Hash,Hasher};
struct Stream(usize);
impl Hash for Stream {
    fn hash<H:Hasher>(&self,h:&mut H) {
        let empty=h.finish();
        for n in [self.0,1,16,24] {h.write_usize(n);h.write_u64(empty);h.write_i32(-13);h.write_u128(223);}
        h.write(&[]);h.write_i8(-3);h.write_i128(-99);
    }
}
#[derive(Eq,PartialEq)]
struct Collision(usize);
impl Hash for Collision {fn hash<H:Hasher>(&self,h:&mut H){h.write_usize(16);h.write(b"x");}}
struct Count(Arc<AtomicUsize>);
impl Drop for Count{fn drop(&mut self){self.0.fetch_add(1,Ordering::Relaxed);}}
fn main(){
    fn check<T:Hash>(v:T,s:&RandomState,b:&impl BuildHasher) {
        let mut plain=s.build_hasher();v.hash(&mut plain);
        let mut got=b.build_hasher();v.hash(&mut got);
        assert_eq!(plain.finish(),got.finish());assert_eq!(s.hash_one(&v),b.hash_one(&v));
    }
    for _ in 0..8 {
        let stock=RandomState::new();let b=prefix::make::<[u8;16]>(stock.clone());
        for n in 0..256 {
            let bytes:Vec<_>=(0..n).map(|v|(v*31+n) as u8).collect();
            check(&bytes,&stock,&b);check(bytes.as_slice(),&stock,&b);check([n as u8;16],&stock,&b);
            check(format!("访客-{n}"),&stock,&b);check((n,n%3,Some(n)),&stock,&b);check(n as i64,&stock,&b);check(Stream(n),&stock,&b);
        }
    }
    let deaths=Arc::new(AtomicUsize::new(0));
    let s=prefix::store::<Collision,Count>(RandomState::new());
    for n in 0..100 {assert!(s.insert(Collision(n),Count(deaths.clone())).is_none());}
    for n in 0..100 {s.read(&Collision(n),|x|assert!(x.is_some()));drop(s.remove(&Collision(n)).unwrap());}
    assert_eq!(deaths.load(Ordering::Relaxed),100);
    let s=prefix::store::<Vec<u8>,u64>(RandomState::new());
    for n in 0..40 {s.insert(vec![n;16],n as u64);}
    for n in 0..40 {assert_eq!(s.read([n;16].as_slice(),|x|x.copied()),Some(n as u64));}
    let _ = std::mem::size_of::<Store<[u8;16],Vec<u8>>>();
    println!("PASS 14336 sample key checks with 8 seeds, build and hash_one; 100 full collisions and synchronous Drop; 40 borrowed lookups");
}
