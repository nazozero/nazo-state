from pathlib import Path
p=Path('test/driver/client/adapter.rs');s=p.read_text()
a='Shared::Bytes(s,_,_)=>s.update(&k,|v|(Change::Keep,match v {None=>-2,Some(entry)=>entry.expires_at.map_or(-1,|end|end.saturating_duration_since(Instant::now()).as_millis() as i64)}))?,'
assert s.count(a)==1;s=s.replace(a,'''Shared::Bytes(s,false,_)=>s.expiration(&k).map_or(-2,|v|v.map_or(-1,|end|end.saturating_duration_since(Instant::now()).as_millis() as i64)),
            '''+a)
a='"getex"=>good(s.update(&k,|o|';assert s.count(a)==1;s=s.replace(a,'''"getex" if !*legacy=>good(s.try_update_expiration(&k, |o| Ok::<_,std::convert::Infallible>((Some(Instant::now()+LONG), o.map(|e|e.value.to_vec())))).unwrap().as_deref()),
                    '''+a);p.write_bytes(s.encode())
