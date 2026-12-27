//! Instance-wide active feature bitmap. Each optional runtime capability sets
//! its bit on activation and clears it on deactivation, allowing the hot path
//! to verify that all inactive features remain dormant with one atomic load.
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

pub(crate) const MEM_UNINIT: u32 = 1 << 0;
pub(crate) const PAUSE_TRANSITION: u32 = 1 << 1;
pub(crate) const PAUSE_STATE: u32 = 1 << 2;
pub(crate) const SHUTDOWN: u32 = 1 << 3;
pub(crate) const FAILOVER: u32 = 1 << 4;
pub(crate) const MONITOR: u32 = 1 << 5;
#[cfg(feature = "replication")]
pub(crate) const FOLLOWER: u32 = 1 << 6;
#[cfg(feature = "replication")]
pub(crate) const PRIMARY: u32 = 1 << 7;
pub(crate) const MEMORY_LIMIT: u32 = 1 << 8;
pub(crate) const TRACKING: u32 = 1 << 9;
pub(crate) const ACL_RESTRICTED: u32 = 1 << 10;
#[cfg(feature = "lua")]
pub(crate) const DEFERRED_COMMAND: u32 = 1 << 13;
#[cfg(feature = "cluster")]
pub(crate) const CLUSTER: u32 = 1 << 11;
#[cfg(feature = "sentinel")]
pub(crate) const SENTINEL: u32 = 1 << 12;

/// Modes that require the full slow session path (pause, shutdown, failover,
/// replication, cluster, or sentinel). Capability-isolated modes
/// (`ACL_RESTRICTED`, `MEMORY_LIMIT`, `TRACKING`, `MONITOR`) are handled
/// inline on the unified path without evicting unrelated commands.
pub(crate) const SLOW_MODES: u32 = {
    #[allow(unused_mut)]
    let mut m = PAUSE_TRANSITION | PAUSE_STATE | SHUTDOWN | FAILOVER;
    #[cfg(feature = "lua")]
    {
        m |= DEFERRED_COMMAND;
    }
    #[cfg(feature = "replication")]
    {
        m |= FOLLOWER | PRIMARY;
    }
    #[cfg(feature = "cluster")]
    {
        m |= CLUSTER;
    }
    #[cfg(feature = "sentinel")]
    {
        m |= SENTINEL;
    }
    m
};

#[derive(Clone, Default)]
pub(crate) struct Modes(Arc<AtomicU32>);

impl Modes {
    pub(crate) fn new(initial: u32) -> Self {
        Self(Arc::new(AtomicU32::new(initial)))
    }

    #[inline(always)]
    pub(crate) fn raw(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }

    #[inline]
    pub(crate) fn set(&self, bits: u32, order: Ordering) {
        self.0.fetch_or(bits, order);
    }

    #[inline]
    pub(crate) fn clear(&self, bits: u32, order: Ordering) {
        self.0.fetch_and(!bits, order);
    }

    #[inline]
    pub(crate) fn set_to(&self, bits: u32, enabled: bool, order: Ordering) {
        if enabled {
            self.set(bits, order);
        } else {
            self.clear(bits, order);
        }
    }
}
