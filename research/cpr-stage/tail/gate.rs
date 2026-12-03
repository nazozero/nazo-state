#[cfg(test)]
mod ownership_gate {
 use super::*;use std::{env,fs,sync::{Arc,mpsc},thread,time::{Instant,Duration}};
 #[test]
 fn pending_writer_and_unrelated_key() {
  let align=env::var("ROUTE").unwrap()=="aligned";
  let path=env::temp_dir().join(format!("outer-gate-{}-{align}",std::process::id()));
  let image=path.with_extension("saved");fs::create_dir(&image).unwrap();
  let db=Arc::new(DeltaStore::<Vec<u8>,Vec<u8>>::open_bytes_with_shards_and_dirty_limit(&path,8,128).unwrap());
  let find=|sid,dirty:Option<usize>|(0u64..1000000).map(|n|n.to_le_bytes().to_vec()).find(|k|db.store.inner.hash_route(k).1==sid&&dirty.is_none_or(|d|db.dirty_shard(k)==d)).unwrap();
  let a=find(7,None);let b=find(0,if align{None}else{Some(db.dirty_shard(&a))});
  db.insert(a.clone(),vec![1]);db.insert(b.clone(),vec![2]);
  let (cut,at)=mpsc::channel();let (resume,resume_rx)=mpsc::channel();let save=db.clone();
  let t=thread::spawn(move||{
   crate::durable::snapshot::CUT_TEST_HOOK.with(|s|*s.borrow_mut()=Some(Box::new(move||{cut.send(()).unwrap();resume_rx.recv_timeout(Duration::from_secs(10)).unwrap();Ok(())})));
   save.compact_bytes_cutrelease().unwrap();
  });
  at.recv_timeout(Duration::from_secs(10)).unwrap();let w=db.clone();let aa=a.clone();
  let wa=thread::spawn(move||{w.insert(aa,vec![3]);});
  let begin=Instant::now();while db.store.inner.shards[7].0.try_read().is_some(){assert!(begin.elapsed()<Duration::from_secs(10));thread::yield_now();}
  let da=db.dirty_shard(&a);let dbid=db.dirty_shard(&b);let available=db.dirty[dbid].try_lock().is_some();
  assert_eq!(available,align);assert_eq!(da!=dbid,align);
  let (done,rx)=mpsc::channel();let w=db.clone();let bb=b.clone();let wb=thread::spawn(move||{w.insert(bb,vec![4]);done.send(()).unwrap();});
  if align{rx.recv_timeout(Duration::from_secs(5)).unwrap();}
  resume.send(()).unwrap();t.join().unwrap();wa.join().unwrap();wb.join().unwrap();
  fs::copy(path.join("state.wal"),image.join("state.wal")).unwrap();
  let old=DeltaStore::<Vec<u8>,Vec<u8>>::open_bytes_with_shards(&image,8).unwrap();old.read(&a,|v|assert_eq!(v.unwrap(),&[1]));old.read(&b,|v|assert_eq!(v.unwrap(),&[2]));drop(old);
  db.save_bytes_cutrelease().unwrap();drop(db);
  let fresh=DeltaStore::<Vec<u8>,Vec<u8>>::open_bytes_with_shards(&path,8).unwrap();fresh.read(&a,|v|assert_eq!(v.unwrap(),&[3]));fresh.read(&b,|v|assert_eq!(v.unwrap(),&[4]));drop(fresh);
  println!("aligned={align} native=[7,0] dirty=[{da},{dbid}] unrelated_dirty_available_before_resume={available} first_image=[1,2] next_image=[3,4]");
  fs::remove_dir_all(path).unwrap();fs::remove_dir_all(image).unwrap();
 }
}
