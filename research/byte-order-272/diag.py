from pathlib import Path
src=Path('source/src');p=src/'lib.rs';p.write_text(p.read_text()+'\n#[doc(hidden)] pub mod scope272;\n')
(src/'scope272.rs').write_bytes(Path('scope.rs').read_bytes())
p=src/'byte_memory/table.rs';s=p.read_text()
a='let value: Box<[u8]> = value.into();\n        let mut t = table.write();'
assert a in s
s=s.replace(a,'''static OUT:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
        let mode=*OUT.get_or_init(|| std::env::var_os("NAZO_INSIDE").is_none());
        let pre=mode.then(||crate::scope272::prepare(value).into_boxed_slice());
        let mut t=crate::scope272::measured(4,||table.write());
        let value=pre.unwrap_or_else(||crate::scope272::prepare(value).into_boxed_slice());''')
p.write_text(s)
p=Path('test/driver/client/adapter.rs');s=p.read_text()
for old,new in [('prior(s.insert(k,bytes.clone()).as_deref())','{let v=nazo_state::scope272::prepare(bytes);let old=s.insert(k,v);let ok=nazo_state::scope272::measured(2,||prior(old.as_deref()));nazo_state::scope272::measured(3,||drop(old));ok}'),('prior(s.insert(&k,bytes).as_deref())','{let old=s.insert(&k,bytes);let ok=nazo_state::scope272::measured(2,||prior(old.as_deref()));nazo_state::scope272::measured(3,||drop(old));ok}')]:
 assert s.count(old)==1;s=s.replace(old,new)
p.write_text(s)
p=Path('test/driver/client/iface.rs');s=p.read_text();a='        let entered=want.then(Instant::now);'
s=s.replace(a,'        nazo_state::scope272::active(want);\n'+a)
s=s.replace('let e=Instant::now();samples.record','let e=Instant::now();nazo_state::scope272::sum(5,(e-entered).as_nanos() as u64);nazo_state::scope272::sum(6,1);nazo_state::scope272::measured(7,||std::hint::black_box(()));nazo_state::scope272::active(false);samples.record')
s=s.replace('    Ok(W{delta','    nazo_state::scope272::finish();\n    Ok(W{delta');p.write_text(s)
p=Path('source/crates/nazo-state-server/src/main.rs');s=p.read_text();a='|| (!out.is_empty()';assert s.count(a)==1
s=s.replace(a,'|| (*OUT.get_or_init(||std::env::var_os("NAZO_IOV").is_some()) && !out.is_empty()')
a='                let mut direct = None;';assert s.count(a)==1
s=s.replace(a,a+'\n                static OUT:std::sync::OnceLock<bool>=std::sync::OnceLock::new();')
p.write_text(s)
