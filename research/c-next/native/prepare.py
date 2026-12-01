#!/usr/bin/env python3
"""Create a study adapter on a disposable checkout; leave production src/ alone."""
from pathlib import Path

root=Path('.')
p=root/'acceptance/closed/config.rs'
s=p.read_text()
s=s.replace('["nazo", "kevy", "redis", "valkey", "generator"]','["nazo", "nazo-bulk", "nazo-inline", "kevy", "redis", "valkey", "generator"]')
anchor='        if c.mode == "durable"\n'
assert s.count(anchor)==1
s=s.replace(anchor,'''        if (c.engine == "nazo-bulk" && c.mode != "durable")
            || (c.engine == "nazo-inline" && (c.mode != "memory" || c.payload != 64))
        {
            return Err("study representation does not match this workload".into());
        }
'''+anchor)
p.write_text(s)
p=root/'acceptance/closed/engines.rs'
s=p.read_text()
a=s.index('pub struct Nazo {')
b=s.index('pub struct Durable {')
c=s.index('pub struct Kevy {')
mem=s[a:b].replace('pub struct Nazo {','pub struct Nazo<V> {').replace('Store<Key, Vec<u8>>','Store<Key, V>')
mem=mem.replace("pub struct NazoWorker<'a>(&'a Nazo);","pub struct NazoWorker<'a, V>(&'a Nazo<V>);")
mem=mem.replace("impl Nazo {","impl<V: Blob> Nazo<V> {").replace("impl Worker for NazoWorker<'_> {","impl<V: Blob> Worker for NazoWorker<'_, V> {")
mem=mem.replace("impl Backend for Nazo {","impl<V: Blob> Backend for Nazo<V> {").replace("NazoWorker<'a>;","NazoWorker<'a, V> where Self:'a;")
mem=mem.replace('d.value(i, 0).to_vec()', 'V::from_slice(d.value(i, 0))').replace('d.value(i, version).to_vec()', 'V::from_slice(d.value(i, version))')
mem=mem.replace('v.map(Vec::as_slice)','v.map(AsRef::as_ref)').replace('old.as_deref()','old.as_ref().map(AsRef::as_ref)')
mem=mem.replace('v.cloned()', 'v.map(|x| x.as_ref().to_vec())')
dur=s[b:c].replace('pub struct Durable {','pub struct Durable<V> {').replace('DurableStore<Key, Vec<u8>>','DurableStore<Key, V>')
dur=dur.replace("pub struct DurableWorker<'a>(&'a Durable);","pub struct DurableWorker<'a, V>(&'a Durable<V>);")
dur=dur.replace("impl Durable {","impl<V: DurableBlob> Durable<V> {").replace("impl Worker for DurableWorker<'_> {","impl<V: DurableBlob> Worker for DurableWorker<'_, V> {")
dur=dur.replace("impl Backend for Durable {","impl<V: DurableBlob> Backend for Durable<V> {").replace("DurableWorker<'a>;","DurableWorker<'a, V> where Self:'a;")
dur=dur.replace('d.value(i, 0).to_vec()', 'V::from_slice(d.value(i, 0))').replace('d.value(i, version).to_vec()', 'V::from_slice(d.value(i, version))')
dur=dur.replace('v.cloned()', 'v.map(|x| x.as_ref().to_vec())')
types='''pub trait Blob: AsRef<[u8]> + Send + Sync {
    fn from_slice(value: &[u8]) -> Self;
}
impl Blob for Vec<u8> {
    #[inline]
    fn from_slice(value: &[u8]) -> Self {
        value.to_vec()
    }
}
impl Blob for [u8; 64] {
    #[inline]
    fn from_slice(value: &[u8]) -> Self {
        value.try_into().unwrap()
    }
}
pub trait DurableBlob: Blob + serde::Serialize + serde::de::DeserializeOwned {}
impl<T: Blob + serde::Serialize + serde::de::DeserializeOwned> DurableBlob for T {}

#[derive(serde::Deserialize)]
#[serde(transparent)]
pub struct BulkBytes(Vec<u8>);
impl AsRef<[u8]> for BulkBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
impl Blob for BulkBytes {
    fn from_slice(value: &[u8]) -> Self {
        Self(value.to_vec())
    }
}
impl serde::Serialize for BulkBytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

pub fn verify_wal_bytes(root: &Path) -> Result<()> {
    std::fs::create_dir(root).map_err(err)?;
    let a=root.join("vec");
    let b=root.join("bulk");
    let left=DurableStore::<u32,Vec<u8>>::open(&a).map_err(err)?;
    let right=DurableStore::<u32,BulkBytes>::open(&b).map_err(err)?;
    let sizes=[0,1,8,64,127,128,4096,65535];
    let make=|size| (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    for (k,size) in sizes.into_iter().enumerate() {
        left.insert(k as u32,make(size)).map_err(err)?;
        right.insert(k as u32,BulkBytes(make(size))).map_err(err)?;
    }
    drop(left);
    drop(right);
    let read=|dir:&Path| -> Result<Vec<u8>> { std::fs::read(dir.join("state.wal")).map_err(err) };
    let x=read(&a)?;
    let y=read(&b)?;
    if x!=y { return Err("WAL bytes differ".into()); }
    let bulk=DurableStore::<u32,BulkBytes>::open(&a).map_err(err)?;
    let vec=DurableStore::<u32,Vec<u8>>::open(&b).map_err(err)?;
    for (k,size) in sizes.into_iter().enumerate() {
        let expected=make(size);
        assert!(bulk.read(&(k as u32),|v| v.is_some_and(|v|v.as_ref()==expected)).map_err(err)?);
        assert!(vec.read(&(k as u32),|v| v.is_some_and(|v|v==&expected)).map_err(err)?);
    }
    println!("{{\\"wal_equal\\":true,\\"cross_reopen\\":true,\\"records\\":{},\\"wal_bytes\\":{}}}",sizes.len(),x.len());
    Ok(())
}
'''
p.write_text(s[:a]+types+mem+dur+s[c:])
p=root/'acceptance/closed/main.rs'
s=p.read_text()
a=s.index('        "nazo" if c.mode')
b=s.index('        "kevy" =>',a)
s=s[:a]+'''        "nazo-inline" => {
            let b = engines::Nazo::<[u8; 64]>::new(c, d);
            Ok(execute(&b, d, c, ticks)?.0)
        }
        "nazo" if c.mode == "memory" => {
            let b = engines::Nazo::<Vec<u8>>::new(c, d);
            Ok(execute(&b, d, c, ticks)?.0)
        }
        "nazo" => durable::<Vec<u8>>(c, d, path, ticks),
        "nazo-bulk" => durable::<engines::BulkBytes>(c, d, path, ticks),
'''+s[b:]
a=s.index('fn main() -> Result<()>')
s=s[:a]+'''fn durable<V: engines::DurableBlob>(c: &Config, d: &Data, path: &Path, ticks: f64) -> Result<Value> {
    let b = engines::Durable::<V>::open(c, d, path, true)?;
    let (mut result, delta) = execute(&b, d, c, ticks)?;
    drop(b);
    let b = engines::Durable::<V>::open(c, d, path, false)?;
    result["clean_reopen_oracle"] = verify(&b, d, c, &delta)?;
    Ok(result)
}

fn syscall_probe(timed: bool) -> Option<unsafe extern "C" fn(libc::c_int)> {
    if !timed {
        return None;
    }
    let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_cnext_probe".as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::c_int)>(ptr) })
    }
}

'''+s[a:]
s=s.replace('    let c = Config::parse()?;', '''    if std::env::args().nth(1).as_deref() == Some("--verify-wal-bytes") {
        let path = std::env::args_os().nth(2).ok_or("missing verification directory")?;
        return engines::verify_wal_bytes(Path::new(&path));
    }
    let c = Config::parse()?;''',1)
s=s.replace('        let cpu_window_start = Instant::now();','''        let marker = syscall_probe(timed);
        if let Some(marker) = marker {
            unsafe { marker(1) };
        }
        let cpu_window_start = Instant::now();''',1)
s=s.replace('        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;', '''        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;
        if let Some(marker) = marker {
            unsafe { marker(0) };
        }''',1)
p.write_text(s)

