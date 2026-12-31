//! Primary-shard addresses shared by independent distributed query capabilities.
pub(crate) mod transport;
use std::net::SocketAddr;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Shard {
    pub(crate) id: String,
    pub(crate) address: SocketAddr,
    pub(crate) password: Vec<u8>,
}
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Topology {
    pub(crate) own: String,
    pub(crate) shards: Vec<Shard>,
}
#[cfg(feature = "timeseries")]
impl Topology {
    pub(crate) fn distributed(&self) -> bool {
        self.shards.len() > 1
    }
    pub(crate) fn local(&self) -> bool {
        !self.distributed() || self.shards.iter().any(|s| s.id == self.own)
    }
}
