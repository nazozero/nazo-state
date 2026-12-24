//! Type-erased `Engine` boundary for non-core command dispatch and search.
//!
//! The 25 hot `FastCmd` commands remain statically monomorphized over `E: Engine`.
//! All remaining command families (`commands::execute`, `search::run`) cross this
//! thin stack-borrowed `&dyn DynEngine` boundary so their code is instantiated
//! once instead of once per storage/database/staging engine wrapper.
//!
//! Every forwarded `Engine` method is declared once in `define_dyn_engine!` below,
//! generating `trait DynEngine`, `impl<E: Engine> DynEngine for E`, and
//! `impl Engine for DynEngineRef<'_>` from one authoritative table.
use super::{Engine, LiveRowVisitor};
use nazo_state::{Change, EntryRef};
use smallvec::SmallVec;
use std::{
    io,
    time::{Duration, Instant},
};

type Entry<'a> = Option<EntryRef<'a, [u8]>>;
type BytesVisitor<'a> = dyn FnMut(Option<&[u8]>) + 'a;
type EntryVisitor<'a> = dyn FnMut(Entry<'_>) + 'a;
type BatchVisitor<'a> = dyn FnMut(&[Option<&[u8]>]) + 'a;
type ChangeEdit<'a> = dyn FnMut(Entry<'_>) -> Change<Vec<u8>> + 'a;
type ByteEditFn<'a> = dyn FnMut(Entry<'_>) -> io::Result<nazo_state::ByteEdit> + 'a;
type TxEdit<'a> = dyn FnMut(&[Entry<'_>]) -> io::Result<Vec<nazo_state::TransactionEdit>> + 'a;
type TxObservedEdit<'a> =
    dyn FnMut(&[Entry<'_>], u64) -> io::Result<Vec<nazo_state::TransactionEdit>> + 'a;
type TxLookupEdit<'a> = dyn FnMut(&[Entry<'_>], &dyn Fn(usize) -> bool) -> io::Result<Vec<nazo_state::TransactionEdit>>
    + 'a;
type ScanVisitor<'a> = dyn FnMut(&[u8], &[u8]) -> io::Result<bool> + 'a;
type GetDelEmit<'a> = dyn FnMut(&mut Vec<u8>, Option<&[u8]>) + 'a;
type ScopeEdit<'a> = dyn FnMut(
        &dyn nazo_state::TransactionRead,
    ) -> io::Result<Vec<(Vec<u8>, nazo_state::TransactionEdit)>>
    + 'a;

macro_rules! define_dyn_engine {
    (
        direct {
            $(
                $(#[$d_meta:meta])*
                fn $d_name:ident(&self $(, $d_arg:ident : $d_ty:ty)* $(,)?) $(-> $d_ret:ty)?;
            )*
        }
        visit_once {
            $(
                $(#[$v_meta:meta])*
                fn $v_name:ident(&self $(, $v_arg:ident : $v_ty:ty)* ; $v_cb:ident : $v_fn:ty => $v_dyn:ty);
            )*
        }
        edit_result {
            $(
                $(#[$e_meta:meta])*
                fn $e_name:ident(&self $(, $e_arg:ident : $e_ty:ty)* ; $e_cb:ident : ($($e_p:ident : $e_pty:ty),*) -> io::Result<($e_out:ty, R)> => $e_dyn:ty);
            )*
        }
        edit_pair {
            $(
                $(#[$p_meta:meta])*
                fn $p_name:ident(&self $(, $p_arg:ident : $p_ty:ty)* ; $p_cb:ident : ($($p_p:ident : $p_pty:ty),*) -> ($p_out:ty, R) => $p_dyn:ty);
            )*
        }
    ) => {
        pub(crate) trait DynEngine {
            $(
                $(#[$d_meta])*
                fn $d_name(&self $(, $d_arg: $d_ty)*) $(-> $d_ret)?;
            )*
            $(
                $(#[$v_meta])*
                fn $v_name(&self $(, $v_arg: $v_ty)*, $v_cb: &mut $v_dyn) -> io::Result<()>;
            )*
            $(
                $(#[$e_meta])*
                fn $e_name(&self $(, $e_arg: $e_ty)*, $e_cb: &mut $e_dyn) -> io::Result<()>;
            )*
            $(
                $(#[$p_meta])*
                fn $p_name(&self $(, $p_arg: $p_ty)*, $p_cb: &mut $p_dyn) -> io::Result<()>;
            )*
            fn replace_snapshot_with_publish(
                &self,
                entries: Vec<nazo_state::SnapshotEntry>,
                published: &mut dyn FnMut(),
            ) -> io::Result<()>;
            fn scan_keys(
                &self,
                id: u64,
                cursor: u64,
                count: usize,
                visit: &mut ScanVisitor<'_>,
            ) -> io::Result<u64>;
            fn remove_many(&self, keys: &[&[u8]]) -> io::Result<usize>;
            fn expire_if(
                &self,
                key: &[u8],
                at: Option<Instant>,
                accept: &mut dyn FnMut(Option<Instant>) -> bool,
            ) -> io::Result<bool>;
            fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>,
                reply: &mut dyn FnMut(&mut Vec<u8>, Option<&[u8]>) -> bool) -> io::Result<()>;
            fn getdel(
                &self,
                key: &[u8],
                out: &mut Vec<u8>,
                typed: bool,
                emit: &mut GetDelEmit<'_>,
            ) -> io::Result<()>;
        }

        impl<E: Engine> DynEngine for E {
            $(
                $(#[$d_meta])*
                fn $d_name(&self $(, $d_arg: $d_ty)*) $(-> $d_ret)? {
                    <E as Engine>::$d_name(self $(, $d_arg)*)
                }
            )*
            $(
                $(#[$v_meta])*
                fn $v_name(&self $(, $v_arg: $v_ty)*, $v_cb: &mut $v_dyn) -> io::Result<()> {
                    <E as Engine>::$v_name(self $(, $v_arg)*, $v_cb)
                }
            )*
            $(
                $(#[$e_meta])*
                fn $e_name(&self $(, $e_arg: $e_ty)*, $e_cb: &mut $e_dyn) -> io::Result<()> {
                    <E as Engine>::$e_name(self $(, $e_arg)*, |$($e_p),*| Ok(($e_cb($($e_p),*)?, ())))
                }
            )*
            $(
                $(#[$p_meta])*
                fn $p_name(&self $(, $p_arg: $p_ty)*, $p_cb: &mut $p_dyn) -> io::Result<()> {
                    <E as Engine>::$p_name(self $(, $p_arg)*, |$($p_p),*| ($p_cb($($p_p),*), ()))
                }
            )*
            fn replace_snapshot_with_publish(
                &self,
                entries: Vec<nazo_state::SnapshotEntry>,
                published: &mut dyn FnMut(),
            ) -> io::Result<()> {
                <E as Engine>::replace_snapshot_with_publish(self, entries, published)
            }
            fn scan_keys(
                &self,
                id: u64,
                cursor: u64,
                count: usize,
                visit: &mut ScanVisitor<'_>,
            ) -> io::Result<u64> {
                <E as Engine>::scan_keys(self, id, cursor, count, visit)
            }
            fn remove_many(&self, keys: &[&[u8]]) -> io::Result<usize> {
                <E as Engine>::remove_many(self, keys.iter().copied())
            }
            fn expire_if(
                &self,
                key: &[u8],
                at: Option<Instant>,
                accept: &mut dyn FnMut(Option<Instant>) -> bool,
            ) -> io::Result<bool> {
                <E as Engine>::expire_if(self, key, at, accept)
            }
            fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>,
                reply: &mut dyn FnMut(&mut Vec<u8>, Option<&[u8]>) -> bool) -> io::Result<()> {
                <E as Engine>::getex(self, key, at, out, reply)
            }
            fn getdel(
                &self,
                key: &[u8],
                out: &mut Vec<u8>,
                typed: bool,
                emit: &mut GetDelEmit<'_>,
            ) -> io::Result<()> {
                if typed {
                    <E as Engine>::getdel::<true>(self, key, out, emit)
                } else {
                    <E as Engine>::getdel::<false>(self, key, out, emit)
                }
            }
        }

        #[derive(Clone, Copy)]
        pub(crate) struct DynEngineRef<'a>(pub(crate) &'a dyn DynEngine);

        impl Engine for DynEngineRef<'_> {
            $(
                $(#[$d_meta])*
                fn $d_name(&self $(, $d_arg: $d_ty)*) $(-> $d_ret)? {
                    self.0.$d_name($($d_arg),*)
                }
            )*
            $(
                $(#[$v_meta])*
                fn $v_name<R>(&self $(, $v_arg: $v_ty)*, $v_cb: $v_fn) -> io::Result<R> {
                    let mut cb = Some($v_cb);
                    let mut out = None;
                    self.0.$v_name($($v_arg,)* &mut |arg| {
                        out = Some(cb.take().unwrap()(arg));
                    })?;
                    Ok(out.unwrap())
                }
            )*
            $(
                $(#[$e_meta])*
                fn $e_name<R>(
                    &self $(, $e_arg: $e_ty)*,
                    $e_cb: impl FnOnce($($e_pty),*) -> io::Result<($e_out, R)>,
                ) -> io::Result<R> {
                    let mut cb = Some($e_cb);
                    let mut out = None;
                    self.0.$e_name($($e_arg,)* &mut |$($e_p),*| {
                        let (res, value) = cb.take().unwrap()($($e_p),*)?;
                        out = Some(value);
                        Ok(res)
                    })?;
                    Ok(out.unwrap())
                }
            )*
            $(
                $(#[$p_meta])*
                fn $p_name<R>(
                    &self $(, $p_arg: $p_ty)*,
                    $p_cb: impl FnOnce($($p_pty),*) -> ($p_out, R),
                ) -> io::Result<R> {
                    let mut cb = Some($p_cb);
                    let mut out = None;
                    self.0.$p_name($($p_arg,)* &mut |$($p_p),*| {
                        let (res, value) = cb.take().unwrap()($($p_p),*);
                        out = Some(value);
                        res
                    })?;
                    Ok(out.unwrap())
                }
            )*
            fn replace_snapshot_with_publish(
                &self,
                entries: Vec<nazo_state::SnapshotEntry>,
                published: impl FnOnce(),
            ) -> io::Result<()> {
                let mut published = Some(published);
                self.0.replace_snapshot_with_publish(entries, &mut || {
                    if let Some(f) = published.take() {
                        f();
                    }
                })
            }
            fn scan_keys(
                &self,
                id: u64,
                cursor: u64,
                count: usize,
                mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
            ) -> io::Result<u64> {
                self.0.scan_keys(id, cursor, count, &mut visit)
            }
            fn remove_many<'a>(
                &self,
                keys: impl ExactSizeIterator<Item = &'a [u8]>,
            ) -> io::Result<usize> {
                let keys: SmallVec<[&[u8]; 8]> = keys.collect();
                self.0.remove_many(&keys)
            }
            fn expire_if(
                &self,
                key: &[u8],
                at: Option<Instant>,
                accept: impl FnOnce(Option<Instant>) -> bool,
            ) -> io::Result<bool> {
                let mut accept = Some(accept);
                self.0
                    .expire_if(key, at, &mut |old| accept.take().unwrap()(old))
            }
            fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>,
                reply: impl FnOnce(&mut Vec<u8>, Option<&[u8]>) -> bool) -> io::Result<()> {
                let mut reply = Some(reply);
                self.0.getex(key, at, out, &mut |out, value| reply.take().unwrap()(out, value))
            }
            fn getdel<const TYPED: bool>(
                &self,
                key: &[u8],
                out: &mut Vec<u8>,
                emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
            ) -> io::Result<()> {
                let mut emit = Some(emit);
                self.0
                    .getdel(key, out, TYPED, &mut |out, value| emit.take().unwrap()(out, value))
            }
        }
    };
}

define_dyn_engine! {
    direct {
        fn is_staged(&self) -> bool;
        fn atomic_commands(&self) -> bool;
        fn opaque_search_catalog(&self) -> bool;
        fn set_backend(&self)->Option<&dyn nazo_state::native::SetBackend>;
        fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection>;
        fn access_config(&self) -> nazo_state::AccessConfig;
        fn configure_access(&self, config: nazo_state::AccessConfig) -> io::Result<()>;
        fn memory_usage(&self) -> io::Result<nazo_state::MemoryUsage>;
        fn logical_key_count(&self) -> io::Result<usize>;
        fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>>;
        fn eviction_candidates(&self, cursor: u64, count: usize) -> io::Result<(u64, Vec<nazo_state::EvictionCandidate>)>;
        fn evict_if_eligible(&self, key: &[u8], volatile: bool) -> io::Result<bool>;
        fn reclaim_memory(&self) -> io::Result<()>;
        fn pubsub(&self, shard: bool) -> Option<&nazo_state::pubsub::PubSub>;
        fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize>;
        #[cfg(feature = "replication")]
        fn replication_active(&self) -> bool;
        fn replication_database(&self) -> u64;
        #[cfg(feature = "replication")]
        fn replicate_effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64);
        #[cfg(feature = "replication")]
        fn replication_failed(&self);
        fn cluster_mode(&self) -> bool;
        #[cfg(feature = "timeseries")]
        fn time_series_cluster(&self) -> Option<&crate::timeseries_cluster::Coordinator>;
        fn trim_slots(&self, ranges: &[(u16, u16)]) -> io::Result<()>;
        fn bitmap_max_bytes(&self) -> usize;
        fn bitmap_default_roaring(&self) -> bool;
        fn bitmap_roaring(&self) -> bool;
        fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()>;
        fn array_config(&self) -> nazo_state::native::ArrayConfig;
        fn stream_config(&self) -> nazo_state::native::StreamConfig;
        fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()>;
        fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()>;
        fn search_matches(&self, key: &[u8]) -> bool;
        #[cfg(feature = "search")]
        fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache>;
        #[cfg(feature = "search")]
        fn search_indexing_options(&self) -> nazo_state::native::search::IndexingOptions;
        fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()>;
        #[cfg(feature = "search")]
        fn index_snapshot(&self, previous: &[nazo_state::native::search::ShardStamp], visit: &mut nazo_state::native::search::ShardVisit<'_>) -> io::Result<Vec<nazo_state::native::search::ShardStamp>>;
        fn command_time(&self) -> Instant;
        fn set_active_expiry(&self, enabled: bool);
        #[cfg(feature = "replication")]
        fn set_replica_mode(&self, replica: bool);
        fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()>;
        fn set_expiry_pause(&self, until: u64);
        fn lazy_expiry_enabled(&self) -> bool;
        fn transfer(&self, op: &crate::transfer::Transfer<'_>) -> io::Result<(crate::transfer::Outcome, bool)>;
        fn list_pushed(&self, key: &[u8]);
        fn barrier(&self) -> io::Result<bool>;
        #[cfg(feature = "lua")]
        fn confirm_current_write(&self) -> io::Result<()>;
        fn migration_cache(&self) -> Option<&crate::commands::migrate::Cache>;
        fn native_durable(&self) -> bool;
        fn checkpoint(&self) -> io::Result<bool>;
        fn flush(&self, selected: Option<nazo_state::DatabaseId>) -> io::Result<()>;
        fn swap_databases(&self, first: nazo_state::DatabaseId, second: nazo_state::DatabaseId) -> io::Result<()>;
        fn parse_swap_databases(&self, first: &[u8], second: &[u8]) -> Result<(nazo_state::DatabaseId, nazo_state::DatabaseId), &'static str>;
        fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>>;
        fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()>;
        fn delete(&self, key: &[u8]) -> io::Result<bool>;
        fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()>;
        fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>>;
        fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>>;
        fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool>;
        fn contains_key(&self, key: &[u8]) -> io::Result<bool>;
        fn replace_if_present(&self, key: &[u8], value: &[u8]) -> io::Result<bool>;
        fn sweep(&self) -> io::Result<()>;
    }
    visit_once {
        #[cfg(feature = "replication")]
        fn replication_entry(&self, physical: &[u8];
            read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R => EntryVisitor<'_>
        );
        fn get(&self, key: &[u8];
            f: impl FnOnce(Option<&[u8]>) -> R => BytesVisitor<'_>
        );
        fn get_projected(&self, key: &[u8];
            f: impl FnOnce(Option<&[u8]>) -> R => BytesVisitor<'_>
        );
        #[cfg(feature = "search")]
        fn index_projection_get(&self, key: &[u8];
            f: impl FnOnce(Option<&[u8]>) -> R => BytesVisitor<'_>
        );
        fn entry(&self, key: &[u8];
            read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R => EntryVisitor<'_>
        );
        fn routing_entry(&self, key: &[u8], at: Instant;
            read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R => EntryVisitor<'_>
        );
        fn read_many_dyn(&self, keys: &[&[u8]];
            read: impl FnOnce(&[Option<&[u8]>]) -> R => BatchVisitor<'_>
        );
    }
    edit_result {
        fn indexed_move(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxEdit<'_>
        );
        fn indexed_rename(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxEdit<'_>
        );
        fn indexed_copy(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxEdit<'_>
        );
        fn indexed_commit(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxEdit<'_>
        );
        fn commit_commands(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxEdit<'_>
        );
        fn commit_observed(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>], expired: u64) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxObservedEdit<'_>
        );
        fn commit_lookup(&self, keys: &[&[u8]];
            run: (rows: &[Option<EntryRef<'_, [u8]>>], expired: &dyn Fn(usize) -> bool) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)> => TxLookupEdit<'_>
        );
        fn command_scope(&self;
            run: (read: &dyn nazo_state::TransactionRead) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)> => ScopeEdit<'_>
        );
        #[cfg(feature = "search")]
        fn index_projection_scope(&self;
            run: (read: &dyn nazo_state::TransactionRead) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)> => ScopeEdit<'_>
        );
        fn indexed_scope(&self, now_ms: u64, written_keys: &[&[u8]];
            run: (read: &dyn nazo_state::TransactionRead) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)> => ScopeEdit<'_>
        );
        fn byte_edit(&self, key: &[u8], intent: nazo_state::native::WriteIntent<'_>;
            prepare: (entry: Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)> => ByteEditFn<'_>
        );
    }
    edit_pair {
        fn update(&self, key: &[u8];
            f: (entry: Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R) => ChangeEdit<'_>
        );
        fn indexed_update(&self, key: &[u8], intent: nazo_state::native::WriteIntent<'_>;
            edit: (entry: Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R) => ChangeEdit<'_>
        );
    }
}
