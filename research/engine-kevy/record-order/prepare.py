"""Move only non-owning fields. Keep user key destruction ahead of user value."""
import re,shutil,sys
from pathlib import Path
src,out=map(Path,sys.argv[1:3])
out.mkdir()
alt=out/"record-order"
alt.mkdir()
shutil.copytree(src/"src",alt/"src")
manifest=(src/"Cargo.toml").read_text().split("[workspace]")[0]
(alt/"Cargo.toml").write_text(manifest.replace('name = "nazo-state"','name = "record-order"'))
store=alt/"src/store.rs"
s=store.read_text()
a=s.index("pub(crate) struct Record<K, V> {")
b=s.index("\n}",a)
header,*fields=s[a:b].splitlines()
assert [line.split(") ")[1].split(":")[0] for line in fields]==["hash","key","value","expires_at"]
attribute = "" if "--rust-layout" in sys.argv[3:] else "#[repr(C)]\n"
store.write_text(s[:a]+attribute+"\n".join([header,fields[3],fields[0],fields[1],fields[2]])+s[b:])
probe='''
#[doc(hidden)]
pub fn diagnostic_record_offsets<K, V>() -> [usize; 6] {
    type R<K, V> = store::Record<K, V>;
    [std::mem::size_of::<R<K,V>>(),std::mem::align_of::<R<K,V>>(),
     std::mem::offset_of!(R<K,V>,hash),std::mem::offset_of!(R<K,V>,key),
     std::mem::offset_of!(R<K,V>,value),std::mem::offset_of!(R<K,V>,expires_at)]
}
'''
for p in [src,alt]:
    with (p/"src/lib.rs").open("a") as f:f.write(probe)
bench=out/"bench"
shutil.copytree(src/"bench",bench,ignore=shutil.ignore_patterns("target"))
p=bench/"Cargo.toml"
s=p.read_text();a='nazo-state = { path = "..",'
assert s.count(a)==1
p.write_text(s.replace(a,f'record-order = {{ path = "../record-order" }}\nnazo-state = {{ path = "{src.resolve()}",'))
p=bench/"closed/engines.rs"
s=p.read_text();a=s.index("pub struct Nazo {");b=s.index("pub struct Durable {")
p.write_text(s[:b]+s[a:b].replace("Nazo","NazoOrder").replace("nazo_state::","record_order::")+s[b:])
p=bench/"closed/main.rs";s=p.read_text();a='            let b = engines::Nazo::new(c, d);'
assert s.count(a)==1
s=s.replace(a,'''            if std::env::var("RECORD_ORDER").as_deref()==Ok("alt") {
                let b=engines::NazoOrder::new(c,d);
                return Ok(execute(&b,d,c,ticks)?.0);
            }
'''+a)
a=s.index("fn main() -> Result<()> {")+len("fn main() -> Result<()> {")
s=s[:a]+'''
    if std::env::var_os("OFFSETS_ONLY").is_some() {
        macro_rules! offsets { ($k:ty,$v:ty)=>{println!("{} {} {:?} {:?}",stringify!($k),stringify!($v),
            nazo_state::diagnostic_record_offsets::<$k,$v>(),record_order::diagnostic_record_offsets::<$k,$v>())}; }
        offsets!([u8;16],Vec<u8>); offsets!(Vec<u8>,Vec<u8>); offsets!([u8;16],i64);
        offsets!(u8,[u8;64]); offsets!([u8;16],Box<[u8]>); return Ok(());
    }
'''+s[a:]
p.write_text(s)
