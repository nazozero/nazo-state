from pathlib import Path
exec(Path('oldadapt.py').read_text())
p=Path('test/driver/client/adapter.rs');s=p.read_text()
s=s.replace('Bytes(nazo_state::ByteStore)','Bytes(nazo_state::ByteStore,bool)').replace('"bytes"=>Self::Bytes','"bytes"|"bytes_legacy"=>Self::Bytes').replace('ByteStore::new(shards) }),','ByteStore::new(shards) },kind=="bytes_legacy"),')
s=s.replace('Shared::Bytes(s)=>','Shared::Bytes(s,_)=>').replace('Shared::Bytes(s,_)=>{\n                if work','Shared::Bytes(s,legacy)=>{\n                if work')
s=s.replace('"xx"|"nx_miss"=>s.update','"xx" if !*legacy=>s.replace_if_present(&k,bytes),\n                    "xx"|"nx_miss"=>s.update')
s=s.replace('"exists"=>s.get(&k,|v|v.is_some())?,','"exists" if !*legacy=>s.contains_key(&k),\n                    "exists"=>s.get(&k,|v|v.is_some())?,')
s=s.replace('"rmw"=>prior(s.update','"rmw" if !*legacy=>prior(s.insert(&k,bytes).as_deref()),\n                    "rmw"=>prior(s.update')
p.write_text(s)
