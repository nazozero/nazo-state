//! Adoption controls against the unmodified public generic Store.
#[cfg(test)]
mod tests {
 use nazo_state::{Store,Change};
 use std::{hash::{Hash,Hasher,BuildHasher},collections::{BTreeMap,hash_map::RandomState},sync::{Arc,atomic::{AtomicUsize,Ordering}},time::{Instant,Duration}};
 #[derive(Eq,PartialEq,Debug)] struct Collision(u64);
 impl Hash for Collision {fn hash<H:Hasher>(&self,h:&mut H){h.write_u8(0)}}
 struct Owned {id:u64,drops:Arc<AtomicUsize>}
 impl Drop for Owned {fn drop(&mut self){self.drops.fetch_add(1,Ordering::Relaxed);}}
 fn control<S:BuildHasher>(h:S){
   let s=Store::with_hasher_and_shards(0,16,h);let drops=Arc::new(AtomicUsize::new(0));let mut made=0;
   let mut value=|id|{made+=1;Owned{id,drops:drops.clone()}};
   for i in 0..257{assert!(s.insert(Collision(i),value(i)).is_none());}
   for i in 0..257{assert_eq!(s.read(&Collision(i),|v|v.unwrap().id),i);}
   assert!(s.transaction([Collision(1),Collision(1)], |_|([Change::Keep,Change::Keep],())).is_err());
   let once=Box::new(9);s.transaction([Collision(0),Collision(256)],move |e|{assert_eq!(e[0].unwrap().value.id,0);drop(once);([Change::Keep,Change::Keep],())}).unwrap();
   let r=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{s.transaction([Collision(0),Collision(256)], |_| ->([Change<Owned>;2],()){panic!("controlled callback")}).unwrap();}));assert!(r.is_err());
   assert_eq!(s.read(&Collision(0),|v|v.unwrap().id),0);
   s.transaction([Collision(0),Collision(256)], |_|([Change::set(value(999)),Change::Delete],())).unwrap();
   assert_eq!(s.read_many_dyn(&[&Collision(0),&Collision(0),&Collision(256)],|v|[v[0].map(|x|x.id),v[1].map(|x|x.id),v[2].map(|x|x.id)]).unwrap(),[Some(999),Some(999),None]);
   assert!(s.set_expiration(&Collision(0),Some(Instant::now()-Duration::from_millis(1))));assert!(s.read(&Collision(0),|v|v.is_none()));
   s.sweep(16);s.shrink_to_fit();
   for i in 257..1024{s.insert(Collision(i),value(i));}
   let owned=s.remove(&Collision(600)).unwrap();assert_eq!(owned.id,600);drop(owned);drop(s);assert_eq!(drops.load(Ordering::Relaxed),made);
 }
 #[test] fn fold_nonclone_collisions_lifetime(){control(foldhash::fast::RandomState::default())}
 #[test] fn std_same_control(){control(RandomState::new())}
 #[test] fn borrowed_string_bytes_and_ordered_hash_stream(){
   for _ in 0..32{
    let h=foldhash::fast::RandomState::default();let strings=Store::with_hasher_and_shards(0,8,h.clone());let bytes=Store::with_hasher_and_shards(0,8,h.clone());
    for text in ["","a","ab","a\0b","数据库🚀"]{strings.insert(text.to_owned(),text.len());bytes.insert(text.as_bytes().to_vec(),text.len());assert_eq!(h.hash_one(text),h.hash_one(text.to_owned()));assert_eq!(h.hash_one(text.as_bytes()),h.hash_one(text.as_bytes().to_vec()));assert_eq!(strings.read(text,|v|v.copied()),Some(text.len()));assert_eq!(bytes.read(text.as_bytes(),|v|v.copied()),Some(text.len()));}
    assert_eq!(strings.read("missing",|v|v.copied()),None);
   }
 }
 #[derive(Eq,PartialEq,Ord,PartialOrd)] struct Stream(u16,Vec<u8>,u128);
 impl Hash for Stream {fn hash<H:Hasher>(&self,h:&mut H){h.write_u16(self.0);h.write_usize(self.1.len());for part in self.1.chunks(3){h.write(part)}h.write_u128(self.2)}}
 #[test] fn randomized_stream_model(){
   let s=Store::with_hasher_and_shards(0,64,foldhash::fast::RandomState::default());let mut model=BTreeMap::new();let mut r=78819u64;
   for i in 0..20000{r^=r<<13;r^=r>>7;r^=r<<17;let id=r%512;let key=||Stream((id%17)as u16,vec![(id%251)as u8;id as usize%65],id as u128);
    if r%3==0{assert_eq!(s.remove(&key()),model.remove(&key()));}else{assert_eq!(s.insert(key(),i),model.insert(key(),i));}
    assert_eq!(s.read(&key(),|v|v.copied()),model.get(&key()).copied());
   }for(k,v)in model{assert_eq!(s.read(&k,|x|x.copied()),Some(v));}
 }
 #[test] fn concurrent_atomic_and_dynamic_reads(){
  let s=Store::with_hasher_and_shards(0,16,foldhash::fast::RandomState::default());s.insert(1u64,0u64);s.insert(2,0);
  std::thread::scope(|scope|{for _ in 0..4{scope.spawn(||{for _ in 0..5000{s.transaction([1,2],|v|{let n=*v[0].unwrap().value+1;assert_eq!(v[0].unwrap().value,v[1].unwrap().value);([Change::set(n),Change::set(n)],())}).unwrap();assert!(s.read_many_dyn(&[&1,&2],|v|v[0]==v[1]).unwrap());}});}});
  assert_eq!(s.read(&1,|v|v.copied()),Some(20000));
 }
 // This confirms stream ambiguity is not dictionary identity loss: Eq still separates keys.
 #[derive(Eq,PartialEq)] enum Width{Small(u8),Wide(u64)}
 impl Hash for Width{fn hash<H:Hasher>(&self,h:&mut H){match self{Self::Small(n)=>h.write_u8(*n),Self::Wide(n)=>h.write_u64(*n)}}}
 #[test] fn upstream_width_counterexample_is_not_dictionary_corruption(){for _ in 0..16{let h=foldhash::fast::RandomState::default();assert_eq!(h.hash_one(Width::Small(1)),h.hash_one(Width::Wide(1)));let s=Store::with_hasher_and_shards(0,4,h);s.insert(Width::Small(1),11);s.insert(Width::Wide(1),22);assert_eq!(s.read(&Width::Small(1),|v|v.copied()),Some(11));assert_eq!(s.read(&Width::Wide(1),|v|v.copied()),Some(22));}}
}
