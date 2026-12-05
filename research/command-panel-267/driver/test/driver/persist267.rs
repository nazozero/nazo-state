use nazo_state::{DurableStore,WriteStore,Change};use kevy_embedded::{Config,Store as Kevy,AppendFsync};use std::{fs,path::Path,sync::Barrier,thread,time::{Instant,Duration}};use serde_json::json;
type Key=[u8;16];enum Db{S(DurableStore<Key,Vec<u8>>),W(WriteStore<Key,Vec<u8>>),K(Kevy)}
macro_rules! on{($db:expr,$s:ident,$n:expr,$k:ident,$e:expr)=>{match $db{Db::S($s)=>$n,Db::W($s)=>$n,Db::K($k)=>$e}}}
fn open(mode:&str,d:&Path)->Db{match mode{"nazo-sync"=>Db::S(DurableStore::open_parallel_with_shards(d,64).unwrap()),"nazo-write"=>Db::W(WriteStore::open_with_shards(d,64).unwrap()),"kevy-sync"|"kevy-write"=>Db::K(Kevy::open(Config::default().with_shards(64).with_ttl_reaper_manual().with_persist(d).with_appendfsync(if mode=="kevy-sync"{AppendFsync::Always}else{AppendFsync::No})).unwrap()),_=>unreachable!()}}
fn flush(db:&Db){match db{Db::S(_)=>{},Db::W(s)=>s.durability_barrier().unwrap(),Db::K(s)=>s.fsync_aof().unwrap()}}
fn mix(mut x:u64)->u64{x^=x>>30;x=x.wrapping_mul(0xbf58476d1ce4e5b9);x^=x>>27;x=x.wrapping_mul(0x94d049bb133111eb);x^(x>>31)}
fn key(id:usize,seed:u64)->Key{let mut k=[0;16];k[..8].copy_from_slice(&mix(id as u64^seed).to_le_bytes());k[8..].copy_from_slice(&(id as u64).to_le_bytes());k}
fn val(p:&[Vec<u8>],id:usize,updated:bool)->&Vec<u8>{&p[(id+if updated{117}else{0})%251]}
fn get(db:&Db,k:&Key)->Option<Vec<u8>>{on!(db,s,s.read(k,|v|v.cloned()).unwrap(),d,d.get(k).unwrap())}
fn ttl(db:&Db,k:Key)->i64{on!(db,s,s.update(k,|e|(Change::Keep,e.map_or(-2,|x|x.expires_at.map_or(-1,|t|t.saturating_duration_since(Instant::now()).as_secs() as i64)))).unwrap(),d,{let t=d.ttl_ms(&k);if t<0{t}else{t/1000}})}
fn set(db:&Db,k:Key,v:&[u8],ttl:bool){on!(db,s,{if ttl{s.insert_until(k,v.to_vec(),Instant::now()+Duration::from_secs(7200)).unwrap()}else{s.insert(k,v.to_vec()).unwrap()};},d,{assert!(if ttl{d.set_with_ttl(&k,v,Duration::from_secs(7200))}else{d.set(&k,v)}.unwrap())})}
fn actual<'a>(op:&'a str,id:usize,seed:u64)->&'a str{if op=="MIX80"||op=="MIX50"{if mix(id as u64^seed)%if op=="MIX80"{5}else{2}==0{"SET"}else{"GET"}}else{op}}
fn operate(db:&Db,op:&str,id:usize,p:&[Vec<u8>],seed:u64){
 let k=key(id,seed);let(old,new)=(val(p,id,false),val(p,id,true));let long=Duration::from_secs(3600);
 match op{
 "GET"=>assert_eq!(get(db,&k).as_ref(),Some(old)),"SET"=>set(db,k,new,false),
 "DEL"=>assert!(on!(db,s,s.remove(k).unwrap().is_some(),d,d.del(&[&k]).unwrap()==1)),
 "EXISTS"=>assert!(on!(db,s,s.read(&k,|v|v.is_some()).unwrap(),d,d.exists(&[&k]).unwrap()==1)),
 "GETDEL"=>assert_eq!(on!(db,s,s.remove(k).unwrap(),d,d.getdel(&k).unwrap()).as_ref(),Some(old)),
 "INCR"=>{let n=on!(db,s,s.update(k,|o|{let e=o.unwrap();let n=std::str::from_utf8(e.value).unwrap().parse::<i64>().unwrap().checked_add(1).unwrap();(Change::Put{value:n.to_string().into_bytes(),expires_at:e.expires_at},n)}).unwrap(),d,d.incr_by(&k,1).unwrap());assert_eq!(n,1)},
 "SET_NX"=>assert!(on!(db,s,s.insert_if_absent(k,new.clone(),None).unwrap(),d,d.setnx(&k,new).unwrap())),
 "SET_XX"=>assert!(on!(db,s,s.update(k,|e|if e.is_some(){(Change::set(new.clone()),true)}else{(Change::Keep,false)}).unwrap(),d,d.atomic_all_shards(|t|Ok(t.exists(&[&k])==1&&t.set(&k,new))).unwrap())),
 "SET_GET"=>assert_eq!(on!(db,s,s.insert(k,new.clone()).unwrap(),d,d.getset(&k,new).unwrap()).as_ref(),Some(old)),
 "SETEX"=>on!(db,s,{s.insert_until(k,new.clone(),Instant::now()+long).unwrap();},d,{assert!(d.set_with_ttl(&k,new,long).unwrap());}),
 "GETEX"=>assert_eq!(on!(db,s,s.update(k,|e|match e{Some(e)=>(Change::until(e.value.clone(),Instant::now()+long),Some(e.value.clone())),None=>(Change::Keep,None)}).unwrap(),d,d.getex(&k,long).unwrap()).as_ref(),Some(old)),
 "EXPIRE"|"PERSIST"=>assert!(on!(db,s,s.set_expiration(&k,(op=="EXPIRE").then(||Instant::now()+long)).unwrap(),d,if op=="EXPIRE"{d.pexpire(&k,3_600_000)}else{d.persist(&k)}.unwrap())),
 "TTL"=>assert!((7080..=7200).contains(&ttl(db,k))),
 "MGET"|"MSET"=>{let ks:[Key;4]=std::array::from_fn(|i|key(id*4+i,seed));if op=="MGET"{let vs=on!(db,s,s.read_many_dyn(&ks.each_ref(),|v|v.iter().map(|o|o.cloned()).collect::<Vec<_>>()).unwrap(),d,{let mut v=vec![];d.mget_with(ks.iter().map(|k|k.as_slice()),|b|v.push(b.map(<[u8]>::to_vec))).unwrap();v});for (i,v) in vs.iter().enumerate(){assert_eq!(v.as_ref(),Some(val(p,id*4+i,false)))}assert_eq!(vs.len(),4)}else{on!(db,s,s.replace_many_owned(ks.iter().enumerate().map(|(i,k)|(*k,val(p,id*4+i,true).clone())).collect()).unwrap(),d,{d.mset(&std::array::from_fn::<_,4,_>(|i|(ks[i].as_slice(),val(p,id*4+i,true).as_slice()))).unwrap();})}}
 _=>unreachable!()}}
fn cpu()->u64{let mut v=libc::timespec{tv_sec:0,tv_nsec:0};unsafe{assert_eq!(libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut v),0)}v.tv_sec as u64*1000000000+v.tv_nsec as u64}
fn main(){let a=std::env::args().collect::<Vec<_>>();let(mode,op)=(&a[1],a[2].as_str());let width=a[3].parse::<usize>().unwrap();let n=a[4].parse::<usize>().unwrap();let num=a[5].parse::<usize>().unwrap();let seed=a[6].parse::<u64>().unwrap();let path=Path::new(&a[7]);let count=num*if matches!(op,"MGET"|"MSET"){4}else{1};let db=open(mode,path);let p:Vec<Vec<u8>>=(0..251).map(|v|(0..width).map(|j|mix(seed^(v*width+j)as u64)as u8).collect()).collect();
 if op!="SET_NX"{for i in 0..count{set(&db,key(i,seed),if op=="INCR"{b"0"}else{val(&p,i,false)},matches!(op,"TTL"|"PERSIST"|"GETEX"))}}flush(&db);
 let ready=Barrier::new(n+1);let go=Barrier::new(n+1);let done=Barrier::new(n+1);
 let(wall,cost,mut lat)=thread::scope(|scope|{let mut jobs=vec![];for w in 0..n{let(db,p,ready,go,done)=(&db,&p,&ready,&go,&done);jobs.push(scope.spawn(move||{let mut l=Vec::with_capacity(num/n);ready.wait();go.wait();for id in (w..num).step_by(n){let t=Instant::now();operate(db,actual(op,id,seed),id,p,seed);l.push(t.elapsed().as_nanos()as u64)}done.wait();l}));}ready.wait();let c=cpu();let t=Instant::now();go.wait();done.wait();if mode.ends_with("write"){flush(&db)}let wall=t.elapsed().as_nanos()as u64;let c=cpu()-c;let lat=jobs.into_iter().flat_map(|j|j.join().unwrap()).collect::<Vec<_>>();(wall,c,lat)});
 lat.sort_unstable();let mem=fs::read_to_string("/proc/self/smaps_rollup").unwrap();let kb=|name:&str|mem.lines().find(|l|l.starts_with(name)).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap();drop(db);let t=Instant::now();let db=open(mode,path);let reopen=t.elapsed().as_secs_f64()*1000.;
 for i in 0..count{let op=actual(op,i,seed);let k=key(i,seed);let v=get(&db,&k);let exp:Option<&[u8]>=match op{"DEL"|"GETDEL"=>None,"INCR"=>Some(b"1"),"SET"|"SET_NX"|"SET_XX"|"SET_GET"|"SETEX"|"MSET"=>Some(val(&p,i,true)),_=>Some(val(&p,i,false))};assert_eq!(v.as_deref(),exp);
 let remain=ttl(&db,k);assert!(match op{"DEL"|"GETDEL"=>remain == -2,"TTL"=>(7080..=7200).contains(&remain),"GETEX"|"EXPIRE"|"SETEX"=>(3480..=3600).contains(&remain),_=>remain== -1},"{op} {remain}");}
 println!("{}",json!({"qps":num as f64*1e9/wall as f64,"cpu_us":cost as f64/1000./num as f64,"p50_us":lat[(num+1)/2-1]as f64/1000.,"p95_us":lat[(num*95+99)/100-1]as f64/1000.,"pss_mib":kb("Pss:")as f64/1024.,"rss_mib":kb("Rss:")as f64/1024.,"reopen_ms":reopen,"verified":count}));
}