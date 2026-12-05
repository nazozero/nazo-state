use std::{collections::hash_map::RandomState,hash::BuildHasher,hint::black_box,time::{Instant,Duration}};
use nazo_state::{Store,Change};
use kevy_embedded::{Config,Store as Kevy};
use hdrhistogram::Histogram;
trait Db{
 fn set(&self,k:&[u8],v:&[u8],ttl:bool);
 fn get(&self,k:&[u8])->Vec<u8>;
 fn last_byte(&self,k:&[u8])->u8;
 fn ttl(&self,k:&[u8])->i64;
}
impl<S:BuildHasher> Db for Store<Vec<u8>,Vec<u8>,S>{
 fn set(&self,k:&[u8],v:&[u8],ttl:bool){drop(if ttl{self.insert_until(k.to_vec(),v.to_vec(),Instant::now()+Duration::from_secs(300))}else{self.insert(k.to_vec(),v.to_vec())});}
 fn get(&self,k:&[u8])->Vec<u8>{self.read(k,|v|v.unwrap().clone())}
 fn last_byte(&self,k:&[u8])->u8{self.read(k,|v|*v.unwrap().last().unwrap())}
 fn ttl(&self,k:&[u8])->i64{self.update(k.to_vec(),|x|(Change::Keep,x.unwrap().expires_at.map_or(-1,|t|t.saturating_duration_since(Instant::now()).as_millis() as i64)))}
}
impl Db for Kevy{
 fn set(&self,k:&[u8],v:&[u8],ttl:bool){if ttl{self.set_with_ttl(k,v,Duration::from_secs(300)).unwrap();}else{self.set(k,v).unwrap();}}
 fn get(&self,k:&[u8])->Vec<u8>{self.get(k).unwrap().unwrap()}
 fn last_byte(&self,k:&[u8])->u8{self.get_with(k,|v|*v.unwrap().last().unwrap()).unwrap()}
 fn ttl(&self,k:&[u8])->i64{self.ttl_ms(k)}
}
fn mix(mut v:u64)->u64{v=(v^(v>>30)).wrapping_mul(0xbf58476d1ce4e5b9);v=(v^(v>>27)).wrapping_mul(0x94d049bb133111eb);v^(v>>31)}
fn cpu()->u64{let mut t=libc::timespec{tv_sec:0,tv_nsec:0};assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64}
fn pin(core:usize){
 unsafe{let mut mask:libc::cpu_set_t=std::mem::zeroed();libc::CPU_SET(core,&mut mask);assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&mask),&mask),0);}
}
fn run(db:impl Db+Sync,a:&[String]){
 use std::sync::Barrier;
 let width:usize=a[3].parse().unwrap();let seed:u64=a[4].parse().unwrap();let timed=a[5]=="timed";let callers:usize=a[7].parse().unwrap();let borrowed=a[2]=="BORROW";let count=if borrowed{65536}else{8192};let per=524288/callers;
 let cpus:Vec<usize>=a[6].split(',').map(|s|s.parse().unwrap()).collect();assert!(cpus.len()>=callers);pin(*cpus.last().unwrap());
 let keys:Vec<_>=(0..count).map(|i|if borrowed{let n=[9,17,23,31,48,97][i%6];let mut k=(0..n).map(|j|mix(seed^((i*128+j)as u64))as u8).collect::<Vec<_>>();k[n-8..].copy_from_slice(&mix(seed^i as u64).to_le_bytes());k}else{format!("k:{i:012}").into_bytes()}).collect();
 let vals:Vec<Vec<u8>>=(0..256).map(|i|(0..width).map(|j|mix(seed^((i*width+j)as u64))as u8).collect()).collect();
 for(i,k)in keys.iter().enumerate(){db.set(k,&vals[i%256],false)}
 let ttl=a[2]=="SETEX";let get=a[2]=="GET"||borrowed;let ready=Barrier::new(callers+1);let start=Barrier::new(callers+1);let end=Barrier::new(callers+1);
 let(wall,cost,hist,maps)=std::thread::scope(|sc|{
  let mut threads=Vec::new();
  for worker in 0..callers{let(db,keys,vals,ready,start,end,cpus)=(&db,&keys,&vals,&ready,&start,&end,&cpus);
   threads.push(sc.spawn(move||{pin(cpus[worker]);let mut h=Histogram::<u64>::new(3).unwrap();let mut last=vec![None;count/callers];ready.wait();start.wait();
    for j in 0..per{let r=mix(seed^(j*callers+worker)as u64);let slot=r as usize%(count/callers);
     let i=if get{r as usize%count}else{slot*callers+worker};let k=&keys[i];let at=timed.then(Instant::now);
     if borrowed{assert_eq!(black_box(db.last_byte(k)),vals[i%256][width-1]);}else if get{let v=black_box(db.get(k));assert_eq!(v.len(),width);assert_eq!(v[width-1],vals[i%256][width-1]);drop(v);}
     else{let b=(r>>48)as usize%256;db.set(k,&vals[b],ttl);last[slot]=Some(b);}
     if let Some(t)=at{h.record((t.elapsed().as_nanos() as u64).max(1)).unwrap();}
    }end.wait();(h,last)}));
  }
  ready.wait();let c=cpu();let begin=Instant::now();start.wait();end.wait();let wall=begin.elapsed().as_nanos()as u64;let cost=cpu()-c;
  let mut hist=Histogram::<u64>::new(3).unwrap();let mut maps=Vec::new();
  for th in threads{let(h,last)=th.join().unwrap();hist.add(&h).unwrap();maps.push(last);}(wall,cost,hist,maps)
 });
 for(i,k)in keys.iter().enumerate(){let last=maps[i%callers][i/callers];assert_eq!(db.get(k),vals[last.unwrap_or(i%256)]);let ms=db.ttl(k);if last.is_some() && ttl{assert!((1..=300000).contains(&ms));}else{assert_eq!(ms,-1);}}
 let q=|p|timed.then(||hist.value_at_quantile(p));let ops=per*callers;assert_eq!(hist.len(),if timed{ops as u64}else{0});
 println!("{}",serde_json::json!({"ops":ops,"ops_s":ops as f64*1e9/wall as f64,"cpu_ns":cost as f64/ops as f64,"p50":q(0.5),"p95":q(0.95),"p99":q(0.99),"p999":q(0.999),"checked":count}));
}
fn main(){let a:Vec<_>=std::env::args().collect();match a[1].as_str(){"default"=>run(Store::with_shards(0,8),&a),"std"=>run(Store::with_hasher_and_shards(0,8,RandomState::new()),&a),"kevy"=>run(Kevy::open(Config::default().with_shards(8).with_ttl_reaper_manual()).unwrap(),&a),_=>panic!()}}
