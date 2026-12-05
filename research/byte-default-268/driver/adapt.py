from pathlib import Path
p=Path('test/driver/client/adapter.rs');s=p.read_text().replace('pub enum Shared { Nazo','pub enum Shared { Bytes(nazo_state::ByteStore), Nazo').replace('            "nazo"=>match work{','            "bytes"=>Self::Bytes(if shards==0 { Store::bytes() } else { nazo_state::ByteStore::new(shards) }),\n            "nazo"=>match work{').replace('_=>Self::Nazo(Store::with_shards(0,shards))','_=>Self::Nazo(if shards==0 { Store::new() } else { Store::with_shards(0,shards) })')
s=s.replace('Shared::Counter(s)=>{s.insert(k,0);}', '''Shared::Bytes(s)=>s.put(&k,if calc{b"0"}else{v},ttl.then(||Instant::now()+INITIAL))?,
            Shared::Counter(s)=>{s.insert(k,0);}''')
s=s.replace('Shared::Nazo(s)=>s.read(k,|v|v.cloned()),','Shared::Bytes(s)=>s.get(k,|v|v.map(<[u8]>::to_vec))?,\n            Shared::Nazo(s)=>s.read(k,|v|v.cloned()),')
s=s.replace('Shared::Nazo(s)=>s.update(k,|v|(Change::Keep,match v {','''Shared::Bytes(s)=>s.update(&k,|v|(Change::Keep,match v {None=>-2,Some(entry)=>entry.expires_at.map_or(-1,|end|end.saturating_duration_since(Instant::now()).as_millis() as i64)}))?,
            Shared::Nazo(s)=>s.update(k,|v|(Change::Keep,match v {''')
s=s.replace('            Shared::Counter(s)=>s.update(k,|old|{let next=', '''            Shared::Bytes(s)=>{
                if work=="incr"{return Ok(s.update(&k,|old|{let e=old.unwrap();let n=std::str::from_utf8(e.value).unwrap().parse::<i64>().unwrap().checked_add(1).unwrap();(Change::Put{value:n.to_string().into_bytes(),expires_at:e.expires_at},n as u64)})?)}
                let ok=match work{
                    "xx"|"nx_miss"=>s.update(&k,|o|if (work=="xx")==o.is_some(){(Change::set(bytes.clone()),true)}else{(Change::Keep,false)})?,
                    "getex"=>good(s.update(&k,|o|match o{Some(e)=>(Change::until(e.value.to_vec(),Instant::now()+LONG),Some(e.value.to_vec())),None=>(Change::Keep,None)})?.as_deref()),
                    "read"=>s.get(&k,good)?,"exists"=>s.get(&k,|v|v.is_some())?,
                    "replace"=>{s.put(&k,bytes,None)?;true},"delete"=>s.delete(&k)?,
                    "getdel"=>good(s.update(&k,|o|(Change::Delete,o.map(|e|e.value.to_vec())))?.as_deref()),
                    "rmw"=>prior(s.update(&k,|o|(Change::set(bytes.clone()),o.map(|e|e.value.to_vec())))?.as_deref()),
                    "ttlset"=>{s.put(&k,bytes,Some(Instant::now()+LONG))?;true},
                    "renew"=>s.expire(&k,Some(Instant::now()+LONG))?,"persist"=>s.expire(&k,None)?,
                    "mget4"=>s.read_many_dyn(&ks.each_ref().map(|k|k.as_slice()),|vs|vs.iter().zip(&ks).all(|(b,k)|b.is_some_and(|b|matches_value(b,k,size))))?,
                    "batch4"=>{s.replace_many(ks.iter().zip(v).map(|(k,b)|(k.as_slice(),b.as_slice())))?;true},
                    _=>unreachable!()
                }; assert!(ok,"{work} ByteStore reply");1
            }
            Shared::Counter(s)=>s.update(k,|old|{let next=''')
p.write_text(s)
