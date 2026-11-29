//! Monomorphic adapters derived from C5's byte reference paths.
//! No trait object or prepared key is used on the measured path.
use crate::{BenchResult, Config, Key, Payloads, Workload, inspect};
use std::collections::hash_map::RandomState;
use std::time::Instant;

pub trait ByteEngine: Sync {
    fn read(&self, key: &Key) -> BenchResult<u64>;
    fn write(&self, key: &Key, payload: &[u8]) -> BenchResult<()>;
    fn check(&self, key: &Key, expected: &[u8]) -> BenchResult<bool>;
    fn resident_len(&self) -> usize;
}

type BoxStore = integrated_state::Store<Key, Vec<u8>, RandomState, false, false, false, false, 4>;
type ArenaStore = integrated_arena::Store<Key, Vec<u8>, RandomState, 4>;
type DirectStore = integrated_direct::Store<Key, Vec<u8>, RandomState, 4>;
type GroupedStore = integrated_grouped_swiss::Store<Key, Vec<u8>, RandomState, 64>;

macro_rules! native_adapter {
    ($name:ident, $store:ty, $read:ident) => {
        pub struct $name($store);
        impl $name {
            pub fn new(c: &Config, keys: &[Key], payloads: &Payloads) -> BenchResult<Self> {
                let store = <$store>::with_shards(c.keys, c.shards);
                for (index, key) in keys.iter().enumerate() {
                    let initial = payloads.initial(index);
                    if c.workload == Workload::TtlRead {
                        store.insert_until(*key, initial, Instant::now() + c.live_ttl());
                    } else {
                        store.insert(*key, initial);
                    }
                }
                Ok(Self(store))
            }
        }
        impl ByteEngine for $name {
            #[inline]
            fn read(&self, key: &Key) -> BenchResult<u64> {
                self.0
                    .$read(key, |value| value.map(|v| inspect(v)))
                    .ok_or_else(|| "unexpected read miss".into())
            }
            #[inline]
            fn write(&self, key: &Key, payload: &[u8]) -> BenchResult<()> {
                self.0.insert(*key, payload.to_vec());
                Ok(())
            }
            fn check(&self, key: &Key, expected: &[u8]) -> BenchResult<bool> {
                Ok(self
                    .0
                    .$read(key, |value| value.is_some_and(|v| v == expected)))
            }
            fn resident_len(&self) -> usize {
                self.0.resident_len()
            }
        }
    };
}
native_adapter!(Baseline, nazo_state::Store<Key, Vec<u8>>, read);
native_adapter!(Boxed, BoxStore, read_direct);
native_adapter!(Arena, ArenaStore, read_direct);
native_adapter!(Direct, DirectStore, read_direct);
native_adapter!(GroupedSwiss, GroupedStore, read_direct);

pub struct Kevy(crate::kevy_reference::Kevy);
impl Kevy {
    pub fn new(c: &Config, keys: &[Key], payloads: &Payloads) -> BenchResult<Self> {
        let store = crate::kevy_reference::Kevy::memory(c.shards).map_err(|e| e.to_string())?;
        for (index, key) in keys.iter().enumerate() {
            let initial = payloads.initial(index);
            if c.workload == Workload::TtlRead {
                store.set_ttl(key, &initial, c.live_ttl())
            } else {
                store.set(key, &initial)
            }
            .map_err(|e| e.to_string())?;
        }
        Ok(Self(store))
    }
}
impl ByteEngine for Kevy {
    #[inline]
    fn read(&self, key: &Key) -> BenchResult<u64> {
        self.0
            .with_value(key, |v| v.map(inspect))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "unexpected read miss".into())
    }
    #[inline]
    fn write(&self, key: &Key, payload: &[u8]) -> BenchResult<()> {
        self.0.set(key, payload).map_err(|e| e.to_string())
    }
    fn check(&self, key: &Key, expected: &[u8]) -> BenchResult<bool> {
        self.0
            .with_value(key, |v| v.is_some_and(|v| v == expected))
            .map_err(|e| e.to_string())
    }
    fn resident_len(&self) -> usize {
        self.0.store.dbsize()
    }
}
