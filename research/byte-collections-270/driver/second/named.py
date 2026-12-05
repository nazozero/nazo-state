from pathlib import Path
p=Path('test/driver/client/adapter.rs')
s=p.read_text().replace('Bytes(nazo_state::ByteStore,bool)','Bytes(std::sync::Arc<nazo_state::ByteStore>,bool,Option<nazo_state::NazoState>)')
a=s.index('=>Self::Bytes(');b=s.index(',\n',a)
s=s[:a]+'''=>{
 let db=nazo_state::NazoState::new();
 let coll=if shards==0 {db.bytes("cache")}else{std::sync::Arc::new(nazo_state::ByteStore::new(shards))};
 Self::Bytes(coll,kind=="bytes_legacy",Some(db))
}'''+s[b:]
s=s.replace('Shared::Bytes(s,_)','Shared::Bytes(s,_,_)').replace('Shared::Bytes(s,legacy)','Shared::Bytes(s,legacy,_)')
p.write_text(s)
