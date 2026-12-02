#!/usr/bin/env python3
"""Apply E's exact bytes adapter to the pinned f950cc7 public benchmark."""
from pathlib import Path
import sys

root=Path(sys.argv[1])
e=Path(sys.argv[2]).read_text()
a,b=e.index("// Explicit schema opt-in"),e.index("#[repr(C)]")
adapter=e[a:b]
assert "s.serialize_bytes(&self.0)" in adapter and "d.deserialize_bytes(BytesVisitor)" in adapter
bench=root/"research/parallel-batched"
p=bench/"main.rs"
s=p.read_text()
# The harness's result and serde_json type names differ from E's private helper.
# Adapter uses its own std Result rather than the public workloads' String Result.
scope='''mod e_bytes {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::{DeserializeOwned, Visitor}};
    include!("e-bulk.rs");

    impl From<Vec<u8>> for Bulk {
        fn from(value: Vec<u8>) -> Self { Self(value) }
    }
}
'''
# Add visibility needed by separate generic adapters, with E's method bodies unchanged.
visible=adapter.replace("struct Bulk(Vec<u8>);","pub(crate) struct Bulk(Vec<u8>);").replace("trait Value:","pub(crate) trait Value:")
(bench/"e-bulk.rs").write_text(visible)
p0=s.index("struct Nazo(DurableStore")
p1=s.index("struct Kevy(",p0)
impl=s[p0:p1]
impl=impl.replace("struct Nazo(DurableStore<Key, Vec<u8>>);","struct Nazo<V>(DurableStore<Key, V>);").replace("impl Engine for Nazo {","impl<V: e_bytes::Value + From<Vec<u8>>> Engine for Nazo<V> {")
impl=impl.replace("value.to_vec()", "V::owned(value)").replace("v.map(Vec::as_slice)", "v.map(e_bytes::Value::bytes)")
impl=impl.replace("e.value.as_slice()", "e.value.bytes()")
impl=impl.replace("Change::set(d.value(i, v + 1))","Change::set(V::from(d.value(i, v + 1)))")
impl=impl.replace("Change::set(d.value(i, a + 1))","Change::set(V::from(d.value(i, a + 1)))")
impl=impl.replace("Change::set(d.value(j, b + 1))","Change::set(V::from(d.value(j, b + 1)))")
s=s[:p0]+scope+impl+s[p1:]
a='''            "nazo" | "nazo_parallel" => run::<Nazo>(&c, &d),'''
assert s.count(a)==1
s=s.replace(a,'''            "nazo" | "nazo_parallel" => match std::env::var("NAZO_STUDY_CODEC").as_deref() {
                Ok("bulk") => run::<Nazo<e_bytes::Bulk>>(&c, &d),
                _ => run::<Nazo<Vec<u8>>>(&c, &d),
            },''')
a="    let engine = E::open(c)?;"
b="    let recovered = E::open(c)?;"
assert s.count(a)==s.count(b)==1
for target,name in ((a,"initial_open"),(b,"clean_reopen")):
    s=s.replace(target,f'''    let {name}_start = Instant::now();
    let {name}_cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
{target}
    let {name}_cpu_ns = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID) - {name}_cpu_start;
    let {name}_wall_ns = {name}_start.elapsed().as_nanos() as u64;''')
a='''    let report = json!({"config":c'''
assert s.count(a)==1
s=s.replace(a,'''    let report = json!({
        "lifecycle":{"initial_open_cpu_ns":initial_open_cpu_ns,"initial_open_wall_ns":initial_open_wall_ns,
            "clean_reopen_cpu_ns":clean_reopen_cpu_ns,"clean_reopen_wall_ns":clean_reopen_wall_ns},
        "config":c''')
p.write_text(s)

