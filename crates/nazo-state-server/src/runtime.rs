//! Shared standalone service initialization and optional capability binding.
use crate::{
    engine::{Engine, EngineSource},
    session::Waiters,
};
use std::{io, net::SocketAddr, sync::Arc};

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: E,
    address: SocketAddr,
) -> io::Result<(Arc<E>, Arc<Waiters>)> {
    let db = Arc::new(db);
    let port = address.port();
    let service = Waiters::unbound();
    #[cfg(any(feature = "cluster", feature = "sentinel"))]
    let mut service = service;
    #[cfg(feature = "cluster")]
    if crate::cluster::CONFIG.get().is_some() {
        service.cluster = crate::cluster::Cluster::open(
            address,
            service.channels.clone(),
            service.shards.clone(),
            service.primary.clone(),
            service.follower.clone(),
        )?;
    }
    #[cfg(feature = "sentinel")]
    if crate::sentinel::enabled() {
        service.sentinel = crate::sentinel::Sentinel::open(address, service.channels.clone())?;
    }
    service.bind_modes();
    let waiters = Arc::new(service);
    #[cfg(feature = "lua")]
    waiters.deferred.bind(&db, &waiters);
    #[cfg(feature = "cluster")]
    waiters.follower.bind_service(&waiters)?;
    let _ = waiters.server_info.set((crate::identity::new(), port));
    waiters.acl.configure()?;
    db.with_engine(|db| {
        waiters.config.initialize(db, &waiters)?;
        waiters.memory.initialize(db)
    })?;

    crate::persistence::bind(&db, &waiters)?;
    #[cfg(feature = "replication")]
    crate::replication::follower::initialize(&db, &waiters, port)?;
    #[cfg(feature = "replication")]
    crate::replication::failover::bind(&db, &waiters)?;
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::bind(&db, &waiters)?;
    #[cfg(all(feature = "search", feature = "cluster"))]
    if waiters.cluster.is_some() {
        crate::search_cluster::bind(&db, &waiters)?;
    }
    #[cfg(feature = "cluster")]
    if let Some(cluster) = waiters.cluster.as_ref() {
        cluster.bind_migration(&db);
        cluster.resume()?;
    }
    #[cfg(feature = "replication")]
    if let Some(&addr) = crate::replication::follower::INITIAL.get() {
        if !<E::View<'static> as Engine>::REPLICATION {
            return Err(io::Error::other("storage does not support replication"));
        }
        waiters.follower.configure(Some(addr))?;
    }
    #[cfg(feature = "cluster")]
    if let Some(cluster) = waiters.cluster.as_ref()
        && let Err(error) = cluster.start()
    {
        // Resume/INITIAL can already have spawned a receiver which owns this
        // runtime. Revoke its epoch and socket before returning a failed bind.
        let _ = waiters.follower.configure(None);
        return Err(error);
    }
    Ok((db, waiters))
}

/// Local maintenance remains available without any replication runtime.
pub(crate) fn sweep(db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
    #[cfg(feature = "replication")]
    {
        waiters.primary.sweep(db, waiters)
    }
    #[cfg(not(feature = "replication"))]
    maintain(db, waiters)
}

pub(crate) fn maintain(db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
    db.sweep()?;
    waiters.memory.admit(db, waiters, false)?;
    #[cfg(feature = "search")]
    waiters.search.sweep(
        db,
        #[cfg(feature = "replication")]
        &waiters.primary,
    )?;
    Ok(())
}
