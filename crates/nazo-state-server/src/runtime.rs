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
    let primary = Arc::<crate::replication::primary::Primary>::default();
    let follower = Arc::<crate::replication::follower::Follower>::default();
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
        cluster,
        shards,
        primary,
        follower,
        ..Default::default()
    });
    let _ = waiters.server_info.set((crate::identity::new(), port));
    waiters.acl.configure()?;
    db.with_engine(|db| {
        waiters.config.initialize(db)?;
        waiters.memory.initialize(db)
    })?;
    #[cfg(feature = "lua")]
    crate::script::work::install(db.clone(), &waiters)?;
    crate::persistence::bind(&db, &waiters)?;
    crate::replication::follower::initialize(&db, &waiters, port)?;
    crate::replication::failover::bind(&db, &waiters)?;
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::bind(&db, &waiters)?;
    crate::search_cluster::bind(&db, &waiters)?;
    if let Some(cluster) = waiters.cluster.as_ref() {
        cluster.resume()?;
    }
    if let Some(&addr) = crate::replication::follower::INITIAL.get() {
        if !<E::View<'static> as Engine>::ATOMIC_COMMANDS {
            return Err(io::Error::other("replica requires atomic storage"));
        }
        waiters.follower.configure(Some(addr))?;
    }
    Ok((db, waiters))
}
