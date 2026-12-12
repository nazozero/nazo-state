//! Shared standalone service initialization and optional capability binding.
use crate::{
    engine::{Engine, EngineSource},
    session::Waiters,
};
use std::{io, net::SocketAddr, sync::Arc};

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: E,
    address: SocketAddr,
    broker: nazo_state::pubsub::PubSub,
) -> io::Result<(Arc<E>, Arc<Waiters>)> {
    let db = Arc::new(db);
    let port = address.port();
    let shards = nazo_state::pubsub::PubSub::default();
    #[cfg(feature = "replication")]
    let primary = Arc::<crate::replication::primary::Primary>::default();
    #[cfg(feature = "replication")]
    let follower = Arc::<crate::replication::follower::Follower>::default();
    #[cfg(feature = "cluster")]
    let cluster = crate::cluster::Cluster::open(
        address,
        broker.clone(),
        shards.clone(),
        primary.clone(),
        follower.clone(),
    )?;
    let waiters = Arc::new(Waiters {
        #[cfg(feature = "sentinel")]
        sentinel: crate::sentinel::Sentinel::open(address, broker.clone())?,
        channels: broker,
        #[cfg(feature = "cluster")]
        cluster,
        shards,
        #[cfg(feature = "replication")]
        primary,
        #[cfg(feature = "replication")]
        follower,
        ..Default::default()
    });
    #[cfg(feature = "cluster")]
    waiters.follower.bind_service(&waiters)?;
    #[cfg(feature = "cluster")]
    if let Some(cluster) = waiters.cluster.as_ref() {
        cluster.bind_service(&waiters)?;
    }
    let _ = waiters.server_info.set((crate::identity::new(), port));
    waiters.acl.configure()?;
    db.with_engine(|db| {
        waiters.config.initialize(db)?;
        waiters.memory.initialize(db)
    })?;
    #[cfg(feature = "lua")]
    crate::script::work::install(db.clone(), &waiters)?;
    crate::persistence::bind(&db, &waiters)?;
    #[cfg(feature = "replication")]
    crate::replication::follower::initialize(&db, &waiters, port)?;
    #[cfg(feature = "replication")]
    crate::replication::failover::bind(&db, &waiters)?;
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::bind(&db, &waiters)?;
    #[cfg(all(feature = "search", feature = "cluster"))]
    crate::search_cluster::bind(&db, &waiters)?;
    #[cfg(feature = "cluster")]
    if let Some(cluster) = waiters.cluster.as_ref() {
        cluster.resume()?;
    }
    #[cfg(feature = "replication")]
    if let Some(&addr) = crate::replication::follower::INITIAL.get() {
        if !<E::View<'static> as Engine>::ATOMIC_COMMANDS {
            return Err(io::Error::other("replica requires atomic storage"));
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
    {
        db.sweep()?;
        waiters.memory.admit(db, waiters, false)?;
        #[cfg(feature = "search")]
        waiters.search.sweep(db)?;
        Ok(())
    }
}
