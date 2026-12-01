#!/usr/bin/env python3
"""Produce a disposable two-arm service study from the immutable ce961375 source."""
from pathlib import Path

def unique(s, before, after):
    assert s.count(before)==1, before
    return s.replace(before,after)

p=Path("crates/nazo-state-server/Cargo.toml")
s=p.read_text()
s=unique(s,'[dependencies]\n','[dependencies]\nserde = { version = "1", features = ["derive"] }\n')
p.write_text(s)
p=Path("Cargo.lock")
s=p.read_text()
start=s.index('name = "nazo-state-server"\n')
end=s.index(']\n',start)
s=s[:end]+' "serde",\n'+s[end:]
p.write_text(s)

p=Path("crates/nazo-state-server/src/engine.rs")
s=p.read_text()
s=unique(s,"use std::io;\n","use serde::{Deserialize, Serialize, Serializer, de::DeserializeOwned};\nuse std::io;\n")
s=unique(s,"pub type Sync = DurableStore<Vec<u8>, Vec<u8>>;\n",'''pub type Sync = DurableStore<Vec<u8>, SyncBytes>;
pub type LegacySync = DurableStore<Vec<u8>, Vec<u8>>;

#[repr(transparent)]
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct SyncBytes(Vec<u8>);

impl Serialize for SyncBytes {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_bytes(&self.0)
    }
}

impl AsRef<[u8]> for SyncBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl From<Vec<u8>> for SyncBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl From<SyncBytes> for Vec<u8> {
    fn from(bytes: SyncBytes) -> Self {
        bytes.0
    }
}
''')
s=unique(s,"pub trait Engine {\n","pub trait Engine {\n    type Value: AsRef<[u8]> + From<Vec<u8>> + Clone;\n")
s=s.replace("Option<&Vec<u8>>","Option<&Self::Value>").replace("Option<EntryRef<'_, Vec<u8>>>) -> (Change<Vec<u8>>, R)","Option<EntryRef<'_, Self::Value>>) -> (Change<Self::Value>, R)")
s=unique(s,"impl Engine for Memory {\n","impl Engine for Memory {\n    type Value = Vec<u8>;\n")
s=unique(s,"impl Engine for Sync {\n","""impl<V> Engine for DurableStore<Vec<u8>, V>
where
    V: AsRef<[u8]> + From<Vec<u8>> + Into<Vec<u8>> + Clone + Serialize + DeserializeOwned,
{
    type Value = V;
""")
s=unique(s,"        drop(match deadline {\n            Some(at) => self.insert_until(key, val, at)?,","        let val = V::from(val);\n        drop(match deadline {\n            Some(at) => self.insert_until(key, val, at)?,")
s=unique(s,"        self.remove(key.to_vec())\n","        self.remove(key.to_vec()).map(|value| value.map(Into::into))\n")
s=s.replace(".map(Vec::as_slice)",".map(AsRef::as_ref)")
s=s.replace(".value.as_slice()", ".value.as_ref()")
s=unique(s,"value: value.to_vec(),\n","value: value.to_vec().into(),\n")
s=unique(s,"value: value.to_string().into_bytes(),\n","value: value.to_string().into_bytes().into(),\n")
s=unique(s,"|entry| number(entry.value)", "|entry| number(entry.value.as_ref())")
s=unique(s,"|v| v.len() > crate::resp::MAX_BULK","|v| v.as_ref().len() > crate::resp::MAX_BULK")
s=unique(s,"|value| value.len() as i64","|value| value.as_ref().len() as i64")
p.write_text(s)

p=Path("crates/nazo-state-server/src/main.rs")
s=p.read_text()
s=unique(s,"use engine::{Engine, Memory, Sync, execute};","use engine::{Engine, LegacySync, Memory, Sync, execute};")
s=unique(s,"    match durable {\n","""    match durable {
        Some(path) if std::env::var_os("NAZO_WIRE_BYTES").is_some_and(|v| v == "legacy") => {
            reactor::serve(
                socket,
                LegacySync::open_with_shards_and_clock(path, 64, engine::clock())?,
                clients,
            )?
        }
""")
p.write_text(s)

p=Path("crates/nazo-state-server/src/engine_tests.rs")
s=p.read_text()
s=unique(s,"impl Engine for PausedRead {\n","impl Engine for PausedRead {\n    type Value = Vec<u8>;\n")
p.write_text(s)

