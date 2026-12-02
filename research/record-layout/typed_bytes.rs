use crate::config::{Config, Data, Key, Work, checked_value};
use crate::engines::{Backend, Worker};
use crate::{Result, execute};
use nazo_state::Store;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(crate) trait Bytes: AsRef<[u8]> + Send + Sync {
    const KIND: &'static str;
    fn owned(bytes: &[u8]) -> Self;
}
impl Bytes for [u8; 64] {
    const KIND: &'static str = "inline_array_64";
    fn owned(bytes: &[u8]) -> Self {
        bytes.try_into().unwrap()
    }
}
impl Bytes for Box<[u8]> {
    const KIND: &'static str = "box_slice";
    fn owned(bytes: &[u8]) -> Self {
        bytes.into()
    }
}
struct Typed<V>(Store<Key, V>, usize);
struct Reader<'a, V>(&'a Typed<V>);

impl<V: Bytes> Worker for Reader<'_, V> {
    #[inline]
    fn apply(
        &mut self, d: &Data, i: usize, write: bool, version: usize, full: bool, c: &Config,
    ) -> Result<u64> {
        let s=&self.0.0;
        match c.workload {
            Work::Read | Work::TtlRead => {
                s.read(&d.keys[i], |v| checked_value(v.map(AsRef::as_ref), d, i, true, full))
            }
            Work::Mixed20 | Work::Mixed50 if !write => {
                s.read(&d.keys[i], |v| checked_value(v.map(AsRef::as_ref), d, i, true, full))
            }
            Work::Write | Work::ChangingWrite | Work::Mixed20 | Work::Mixed50 => {
                s.insert(d.keys[i], V::owned(d.value(i, version)));
                Ok(0)
            }
            _ => Err("unsupported typed representation workload".into()),
        }
    }
}

impl<V: Bytes> Backend for Typed<V> {
    type Worker<'a> = Reader<'a,V> where V:'a;
    fn worker(&self, _: &Config) -> Result<Self::Worker<'_>> {
        Ok(Reader(self))
    }
    fn maintain(&self) -> Result<()> {
        self.0.sweep(self.1);
        Ok(())
    }
    fn snapshot(&self, d: &Data, _: &Config) -> Result<Vec<Vec<u8>>> {
        d.keys.iter().map(|k| {
            self.0.read(k, |v| v.map(|x| x.as_ref().to_vec()))
                .ok_or_else(|| "missing byte value".into())
        }).collect()
    }
    fn configuration(&self) -> Value {
        json!({"mode":"Memory","value_type":V::KIND,"shards":self.1})
    }
}

pub(crate) fn run<V: Bytes>(c: &Config, d: &Data, ticks: f64) -> Result<Value> {
    let store: Store<Key,V> = Store::with_shards(c.keys,c.shards);
    let deadline = Instant::now() + Duration::from_millis(c.ttl_ms);
    for (i, key) in d.keys.iter().enumerate() {
        let value = V::owned(d.value(i,0));
        if c.workload.ttl() {
            store.insert_until(*key,value,deadline);
        } else {
            store.insert(*key,value);
        }
    }
    Ok(execute(&Typed(store,c.shards),d,c,ticks)?.0)
}
