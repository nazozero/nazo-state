use crate::wire::Wire;
use nazo_state::{Change,Store};
use kevy_embedded::{Config,Store as Kevy};
use std::io;
use std::sync::atomic::{AtomicU64,Ordering};
use std::time::{Duration,Instant};

pub static SEED: std::sync::OnceLock<u64>=std::sync::OnceLock::new();
fn mix(mut x:u64)->u64{x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);x^(x>>31)}
pub type Key=[u8;16];
pub type Res<T>=Result<T,Box<dyn std::error::Error+Send+Sync>>;
pub const LONG:Duration=Duration::from_secs(3600);
pub const INITIAL:Duration=Duration::from_secs(1800);
pub fn key(id:usize)->Key {
    let mut result=[0;16];result[..8].copy_from_slice(&mix(id as u64^*SEED.get().unwrap()).to_le_bytes());
    result[8..].copy_from_slice(&(id as u64^0xa190_6f13_9cd7_22ab).to_le_bytes());result
}
pub fn stamp(dst:&mut [u8],k:&Key,version:u8){dst[..16].copy_from_slice(k);dst[16]=version;}
fn matches_value(v:&[u8],k:&Key,size:usize)->bool {
    v.len()==size && &v[..16]==k && v[16]<=1 && v[size-1]==0x6e
}
pub fn fill(size:usize)->Vec<u8>{{let mut v=(0..size).map(|i|mix(i as u64^*SEED.get().unwrap())as u8).collect::<Vec<_>>();v[size-1]=0x6e;v}}
pub enum Shared { Bytes(std::sync::Arc<nazo_state::ByteStore>,bool,Option<nazo_state::NazoState>), Nazo(Store<Key,Vec<u8>>), Counter(Store<Key,i64>), Native(Store<Key,AtomicU64>), Kevy(Kevy), Net(String) }
impl Shared {
    pub fn open(kind:&str,work:&str,shards:usize,addr:&str)->Res<Self>{
        Ok(match kind {
            "bytes"|"bytes_legacy"=>{
 let db=nazo_state::NazoState::new();
 let coll=if shards==0 {db.bytes("cache")}else{std::sync::Arc::new(nazo_state::ByteStore::new(shards))};
 Self::Bytes(coll,kind=="bytes_legacy",Some(db))
},
            "nazo"=>match work{
                "native_atomic"=>Self::Native(Store::with_shards(0,shards)),_=>Self::Nazo(if shards==0 { Store::new() } else { Store::with_shards(0,shards) })},
            "kevy"=> Self::Kevy(Kevy::open(Config::default().with_shards(shards).with_ttl_reaper_manual())?),
            "redis"|"valkey"=>Self::Net(addr.to_owned()),
            _=>return Err(io::Error::other("unknown engine").into())
        })
    }
    pub fn connect(&self)->Res<Api<'_>>{
        let net=if let Self::Net(addr)=self {Some(Wire::connect(addr)?)}else{None};
        Ok(Api{inner:self,net})
    }
}
pub struct Api<'a>{inner:&'a Shared,net:Option<Wire>}
impl Api<'_> {
    pub fn seed(&mut self,k:Key,v:&[u8],calc:bool,ttl:bool)->Res<()>{
        match self.inner{
            Shared::Bytes(s,_,_)=>s.put(&k,if calc{b"0"}else{v},ttl.then(||Instant::now()+INITIAL))?,
            Shared::Counter(s)=>{s.insert(k,0);}
            Shared::Native(s)=>{s.insert(k,AtomicU64::new(0));}
            Shared::Nazo(s)=>{if calc{s.insert(k,b"0".to_vec());}else if ttl {s.insert_until(k,v.to_vec(),Instant::now()+INITIAL);}else{s.insert(k,v.to_vec());}}
            Shared::Kevy(s)=>{if calc{s.set(&k,b"0")?;}else if ttl{s.set_with_ttl(&k,v,INITIAL)?;}else{s.set(&k,v)?;}}
            Shared::Net(_)=>{
                if calc { self.net.as_mut().unwrap().simple(&[b"SET",&k,b"0"],b"OK")?; }
                else if ttl { self.net.as_mut().unwrap().simple(&[b"SET",&k,v,b"PX",b"1800000"],b"OK")?; }
                else { self.net.as_mut().unwrap().simple(&[b"SET",&k,v],b"OK")?; }
            }
        }; Ok(())
    }
    pub fn get(&mut self,k:&Key)->Res<Option<Vec<u8>>>{
        Ok(match self.inner{
            Shared::Bytes(s,_,_)=>s.get_owned(k),
            Shared::Nazo(s)=>s.read(k,|v|v.cloned()),
            Shared::Kevy(s)=>s.get(k)?,
            Shared::Net(_)=>self.net.as_mut().unwrap().bulk(&[b"GET",k])?.map(<[u8]>::to_vec),
            _=>unreachable!(),
        })
    }
    pub fn check_counter(&mut self,k:&Key)->Res<i64>{
        Ok(match self.inner{
            Shared::Counter(s)=>s.read(k,|v|*v.unwrap()),
            Shared::Native(s)=>s.read(k,|v|v.unwrap().load(Ordering::Relaxed) as i64),
            _=>std::str::from_utf8(&self.get(k)?.unwrap())?.parse()?,
        })
    }
    pub fn query_ttl(&mut self,k:Key)->Res<i64>{
        Ok(match self.inner{
            Shared::Bytes(s,_,_)=>s.update(&k,|v|(Change::Keep,match v {None=>-2,Some(entry)=>entry.expires_at.map_or(-1,|end|end.saturating_duration_since(Instant::now()).as_millis() as i64)}))?,
            Shared::Nazo(s)=>s.update(k,|v|(Change::Keep,match v {
                None=>-2,Some(entry)=>match entry.expires_at {
                    None=>-1,Some(end)=>end.saturating_duration_since(Instant::now()).as_millis() as i64,
                }
            })),
            Shared::Kevy(s)=>s.ttl_ms(&k),
            Shared::Net(_)=>self.net.as_mut().unwrap().integer(&[b"PTTL",&k])?,
            _=>unreachable!()
        })
    }
    pub fn apply(&mut self,work:&str,ks:[Key;4],v:&[Vec<u8>;4],do_write:bool)->Res<u64>{
        let k=ks[0];let bytes=&v[0];let size=bytes.len();
        let good=|v:Option<&[u8]>|v.is_some_and(|b|matches_value(b,&k,size));
        match work {
            "mix20"|"mix50"=>return self.apply(if do_write{"replace"}else{"read"},ks,v,false),
            "ttl"=>{assert!(self.query_ttl(k)?>0);return Ok(1)}
            "owned"=>{assert!(good(self.get(&k)?.as_deref()));return Ok(1)}
            _=>{}
        }
        let prior=|value:Option<&[u8]>|good(value) && value.unwrap()[16]==1-bytes[16];
        let result=match self.inner{
            Shared::Bytes(s,legacy,_)=>{
                if work=="incr"{return Ok(s.update(&k,|old|{let e=old.unwrap();let n=std::str::from_utf8(e.value).unwrap().parse::<i64>().unwrap().checked_add(1).unwrap();(Change::Put{value:n.to_string().into_bytes(),expires_at:e.expires_at},n as u64)})?)}
                let ok=match work{
                    "xx" if !*legacy=>s.replace_if_present(&k,bytes),
                    "xx"|"nx_miss"=>s.update(&k,|o|if (work=="xx")==o.is_some(){(Change::set(bytes.clone()),true)}else{(Change::Keep,false)})?,
                    "getex"=>good(s.update(&k,|o|match o{Some(e)=>(Change::until(e.value.to_vec(),Instant::now()+LONG),Some(e.value.to_vec())),None=>(Change::Keep,None)})?.as_deref()),
                    "read"=>s.get(&k,good)?,"exists" if !*legacy=>s.contains_key(&k),
                    "exists"=>s.get(&k,|v|v.is_some())?,
                    "replace"=>{s.set(&k,bytes);true},"delete"=>s.delete(&k)?,
                    "getdel"=>good(s.take(&k).as_deref()),
                    "rmw" if !*legacy=>prior(s.insert(&k,bytes).as_deref()),
                    "rmw"=>prior(s.update(&k,|o|(Change::set(bytes.clone()),o.map(|e|e.value.to_vec())))?.as_deref()),
                    "ttlset"=>{s.put(&k,bytes,Some(Instant::now()+LONG))?;true},
                    "renew"=>s.expire(&k,Some(Instant::now()+LONG))?,"persist"=>s.expire(&k,None)?,
                    "mget4"=>s.read_many_dyn(&ks.each_ref().map(|k|k.as_slice()),|vs|vs.iter().zip(&ks).all(|(b,k)|b.is_some_and(|b|matches_value(b,k,size))))?,
                    "batch4"=>{s.replace_many(ks.iter().zip(v).map(|(k,b)|(k.as_slice(),b.as_slice())))?;true},
                    _=>unreachable!()
                }; assert!(ok,"{work} ByteStore reply");1
            }
            Shared::Counter(s)=>s.update(k,|old|{let next=*old.unwrap().value+1;(Change::set(next),next)}) as u64,
            Shared::Native(s)=>s.read(&k,|v|v.unwrap().fetch_add(1,Ordering::Relaxed)+1),
            Shared::Nazo(s)=>{
                if work=="incr"{return Ok(s.update(k,|old|{let e=old.unwrap();let n=std::str::from_utf8(e.value).unwrap().parse::<i64>().unwrap().checked_add(1).unwrap();(Change::Put{value:n.to_string().into_bytes(),expires_at:e.expires_at},n as u64)}))}
                let expected=match work{
                    "xx"=>s.update(k,|old|if old.is_some(){(Change::set(bytes.clone()),true)}else{(Change::Keep,false)}),
                    "getex"=>good(s.update(k,|old|match old{Some(e)=>(Change::until(e.value.clone(),Instant::now()+LONG),Some(e.value.clone())),None=>(Change::Keep,None)}).as_deref()),
                    "read"=>s.read(&k,|v|good(v.map(Vec::as_slice))),
                    "miss"=>s.read(&k,|v|v.is_none()),
                    "exists"=>s.read(&k,|v|v.is_some()),
                    "insert"=>s.insert(k,bytes.clone()).is_none(),
                    "replace"=>{drop(s.insert(k,bytes.clone()));true},
                    "delete"=>s.remove(&k).is_some(),
                    "getdel"=>good(s.remove(&k).as_deref()),
                    "rmw"=>prior(s.insert(k,bytes.clone()).as_deref()),
                    "nx_hit"=>!s.insert_if_absent(k,bytes.clone(),None),
                    "nx_miss"=>s.insert_if_absent(k,bytes.clone(),None),
                    "ttlset"=>{drop(s.insert_until(k,bytes.clone(),Instant::now()+LONG));true},
                    "renew"=>s.set_expiration(&k,Some(Instant::now()+LONG)),
                    "persist"=>s.set_expiration(&k,None),
                    "mget4"=>s.read_many_dyn(&ks.each_ref(),|vs|vs.iter().zip(&ks).all(|(v,k)|v.is_some_and(|b|matches_value(b,k,size))))?,
                    "batch4"=>{s.replace_many_owned(ks.iter().enumerate().map(|(i,k)|(*k,v[i].clone())).collect())?;true},
                    "atomic4"=>s.transaction(ks,|_|(std::array::from_fn(|i|Change::set(v[i].clone())),())).is_ok(),
                    _=>unreachable!(),
                };assert!(expected,"{work} Nazo reply");1
            }
            Shared::Kevy(s)=>{
                if work=="incr"{return Ok(s.incr_by(&k,1)? as u64)}
                let expected=match work{
                    "xx"=>s.atomic_all_shards(|tx|Ok(if tx.exists(&[&k])==1{tx.set(&k,bytes)}else{false}))?,
                    "getex"=>good(s.getex(&k,LONG)?.as_deref()),
                    "read"=>s.get_with(&k,good)?,
                    "miss"=>s.get_with(&k,|v|v.is_none())?,
                    "exists"=>s.exists(&[&k])?==1,
                    "insert"|"replace"=>s.set(&k,bytes)?,
                    "delete"=>s.del(&[&k])?==1,
                    "getdel"=>good(s.getdel(&k)?.as_deref()),
                    "rmw"=>prior(s.getset(&k,bytes)?.as_deref()),
                    "nx_hit"=>!s.setnx(&k,bytes)?,
                    "nx_miss"=>s.setnx(&k,bytes)?,
                    "ttlset"=>s.set_with_ttl(&k,bytes,LONG)?,
                    "renew"=>s.pexpire(&k,3_600_000)?,
                    "persist"=>s.persist(&k)?,
                    "mget4"=>{
                        let mut i=0;let mut pass=true;
                        s.mget_with(ks.iter().map(|k|k.as_slice()),|b|{
                            pass&=b.is_some_and(|b|matches_value(b,&ks[i],size));i+=1;
                        })?;i==4&&pass
                    }
                    "batch4"=>{s.mset(&std::array::from_fn::<_,4,_>(|i|(ks[i].as_slice(),v[i].as_slice())))?;true},
                    "atomic4"=>{s.atomic_all_shards(|tx|{for (i,k) in ks.iter().enumerate(){tx.set(k,&v[i]);}Ok(())})?;true},
                    _=>unreachable!(),
                };assert!(expected,"{work} Kevy reply");1
            }
            Shared::Net(_)=>{
                let n=self.net.as_mut().unwrap();
                match work{
                    "read"=>assert!(good(n.bulk(&[b"GET",&k])?)),
                    "miss"=>assert!(n.bulk(&[b"GET",&k])?.is_none()),
                    "exists"=>assert_eq!(n.integer(&[b"EXISTS",&k])?,1),
                    "insert"|"replace"=>n.simple(&[b"SET",&k,bytes],b"OK")?,
                    "delete"=>assert_eq!(n.integer(&[b"DEL",&k])?,1),
                    "getdel"=>assert!(good(n.bulk(&[b"GETDEL",&k])?)),
                    "rmw"=>assert!(prior(n.bulk(&[b"SET",&k,bytes,b"GET"])?)),
                    "nx_hit"=>assert!(n.nil_or_ok(&[b"SET",&k,bytes,b"NX"])?==false),
                    "nx_miss"=>assert!(n.nil_or_ok(&[b"SET",&k,bytes,b"NX"])?),
                    "ttlset"=>n.simple(&[b"SET",&k,bytes,b"PX",b"3600000"],b"OK")?,
                    "renew"=>assert_eq!(n.integer(&[b"PEXPIRE",&k,b"3600000"])?,1),
                    "persist"=>assert_eq!(n.integer(&[b"PERSIST",&k])?,1),
                    "incr"=>return Ok(n.integer(&[b"INCR",&k])? as u64),
                    "mget4"=>{let i=n.mget4(&ks,|i,data|matches_value(data,&ks[i],size))?;assert!(i);}
                    "atomic4"|"batch4"=>n.simple(&[b"MSET",&ks[0],&v[0],&ks[1],&v[1],&ks[2],&v[2],&ks[3],&v[3]],b"OK")?,
                    "pipe_get4"=>assert!(n.pipe4(&ks,|i,data|matches_value(data,&ks[i],size))?),
                    _=>unreachable!(),
                };1
            }
        };Ok(result)
    }
}

