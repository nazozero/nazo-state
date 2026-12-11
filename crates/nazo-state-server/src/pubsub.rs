//! Publication side effects shared by direct, EXEC and Lua execution.
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, int},
    session::Waiters,
};
use nazo_state::pubsub::{PubSub, PublicationBatch};
use std::{cell::RefCell, io};

pub(crate) trait Source {
    fn broker(&self, shard: bool) -> &PubSub;
    fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize>;
    #[cfg(all(feature = "lua", feature = "replication"))]
    fn function(&self, args: Args<'_>);
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool;
    #[cfg(feature = "replication")]
    fn effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64);
    #[cfg(feature = "replication")]
    fn failed(&self);
}

#[cfg(feature = "cluster")]
type ClusterPublication = (Vec<u8>, Vec<u8>, bool);

pub(crate) struct Pending<'a> {
    #[cfg(feature = "replication")]
    _owner: crate::replication::effects::Owner,
    waiters: &'a Waiters,
    batches: RefCell<Option<(PublicationBatch<'a>, PublicationBatch<'a>)>>,
    #[cfg(feature = "cluster")]
    broadcasts: RefCell<Vec<ClusterPublication>>,
    #[cfg(feature = "replication")]
    replications: RefCell<crate::replication::primary::Publications>,
}
impl Source for Pending<'_> {
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool {
        self.waiters.primary.active()
    }
    #[cfg(feature = "replication")]
    fn effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        self.replications.borrow_mut().effect(frame, keys, owner);
    }
    #[cfg(feature = "replication")]
    fn failed(&self) {
        self.replications.borrow_mut().failed = true;
    }
    fn broker(&self, shard: bool) -> &PubSub {
        Pending::broker(self, shard)
    }
    fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize> {
        Pending::publish(self, channel, payload, shard)
    }
    #[cfg(all(feature = "lua", feature = "replication"))]
    fn function(&self, args: Args<'_>) {
        if self.waiters.primary.active() {
            self.replications.borrow_mut().function(args);
        }
    }
}
impl<'a> Pending<'a> {
    pub(crate) fn new(waiters: &'a Waiters) -> Self {
        Self {
            #[cfg(feature = "replication")]
            _owner: crate::replication::effects::Owner::enter(waiters.primary.active()),
            waiters,
            batches: RefCell::new(None),
            #[cfg(feature = "cluster")]
            broadcasts: RefCell::new(Vec::new()),
            #[cfg(feature = "replication")]
            replications: RefCell::default(),
        }
    }
    pub(crate) fn begin(&self) {
        let waiters: &'a Waiters = self.waiters;
        self.batches.borrow_mut().get_or_insert_with(|| {
            (
                waiters.channels.publication_batch(),
                waiters.shards.publication_batch(),
            )
        });
    }
    pub(crate) fn broker(&self, shard: bool) -> &PubSub {
        self.begin();
        if shard {
            &self.waiters.shards
        } else {
            &self.waiters.channels
        }
    }
    pub(crate) fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize> {
        let count = self.broker(shard).publish(channel, payload);
        #[cfg(feature = "replication")]
        if self.waiters.primary.active() && crate::replication::effects::replicate_enabled() {
            self.replications
                .borrow_mut()
                .publish(channel, payload, shard);
        }
        #[cfg(feature = "cluster")]
        if self.waiters.cluster_mode() {
            self.broadcasts
                .borrow_mut()
                .push((channel.to_vec(), payload.to_vec(), shard));
        }
        Ok(count)
    }
    /// Called after the data operation has durably published. No subscriber
    /// sees an uncommitted publication, including on a WAL error or WATCH abort.
    pub(crate) fn commit(self) -> io::Result<()> {
        #[cfg(feature = "replication")]
        self.waiters
            .primary
            .publish_batch(self.replications.into_inner());
        #[cfg(feature = "cluster")]
        let mut failure = None;
        #[cfg(not(feature = "cluster"))]
        let failure: Option<io::Error> = None;
        #[cfg(feature = "cluster")]
        if let Some(cluster) = &self.waiters.cluster {
            for (channel, payload, shard) in self.broadcasts.into_inner() {
                if let Err(error) = cluster.publish(&channel, &payload, shard) {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some((normal, shards)) = self.batches.into_inner() {
            shards.commit();
            normal.commit();
        }
        failure.map_or(Ok(()), Err)
    }
}

pub(crate) fn publish(
    waiters: &Waiters,
    channel: &[u8],
    payload: &[u8],
    shard: bool,
) -> io::Result<usize> {
    let broker = if shard {
        &waiters.shards
    } else {
        &waiters.channels
    };
    let count = broker.publish(channel, payload);
    #[cfg(feature = "replication")]
    if crate::replication::effects::replicate_enabled() {
        waiters.primary.publish(channel, payload, shard);
    }
    #[cfg(feature = "cluster")]
    if let Some(cluster) = &waiters.cluster {
        cluster.publish(channel, payload, shard)?;
    }
    Ok(count)
}

pub(crate) fn command(db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    if a.at(0).eq_ignore_ascii_case(b"PUBSUB") {
        let empty = PubSub::default();
        introspect(
            a,
            db.pubsub(false).unwrap_or(&empty),
            db.pubsub(true).unwrap_or(&empty),
            out,
        );
    } else if a.len() != 3 {
        resp::wrong_arity(out, a.at(0));
    } else {
        int(
            out,
            db.publish(a.at(1), a.at(2), a.at(0).eq_ignore_ascii_case(b"SPUBLISH"))? as i64,
        );
    }
    Ok(())
}

pub(crate) fn introspect(a: Args<'_>, channels: &PubSub, shards: &PubSub, out: &mut Vec<u8>) {
    let Some(sub) = a.get(1) else {
        resp::wrong_arity(out, b"pubsub");
        return;
    };
    let is = |name: &[u8]| sub.eq_ignore_ascii_case(name);
    if is(b"CHANNELS") || is(b"SHARDCHANNELS") {
        if a.len() > 3 {
            out.extend_from_slice(b"-ERR unknown subcommand or wrong number of arguments for '");
            out.extend(
                sub.iter()
                    .take_while(|&&b| b != 0)
                    .map(|&b| if b == b'\r' || b == b'\n' { b' ' } else { b }),
            );
            out.extend_from_slice(b"'. Try PUBSUB HELP.\r\n");
            return;
        }
        let broker = if is(b"CHANNELS") { channels } else { shards };
        let names = broker.channels(a.get(2));
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', names.len() as i64));
        for name in names {
            bulk(out, Some(&name));
        }
    } else if is(b"NUMSUB") || is(b"SHARDNUMSUB") {
        let broker = if is(b"NUMSUB") { channels } else { shards };
        let names = a.tail(2).collect::<Vec<_>>();
        let counts = broker.numsub(&names);
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'*',
            (2 * names.len()) as i64,
        ));
        for (name, count) in names.into_iter().zip(counts) {
            bulk(out, Some(name));
            int(out, count as i64);
        }
    } else if is(b"NUMPAT") {
        if a.len() != 2 {
            resp::wrong_arity(out, b"pubsub|numpat");
        } else {
            int(out, channels.numpat() as i64);
        }
    } else if is(b"HELP") {
        if a.len() != 2 {
            resp::wrong_arity(out, b"pubsub|help");
            return;
        }
        let lines = [
            "PUBSUB <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
            "CHANNELS [<pattern>]",
            "    Return the currently active channels matching a <pattern> (default: '*').",
            "NUMPAT",
            "    Return number of subscriptions to patterns.",
            "NUMSUB [<channel> ...]",
            "    Return the number of subscribers for the specified channels, excluding",
            "    pattern subscriptions(default: no channels).",
            "SHARDCHANNELS [<pattern>]",
            "    Return the currently active shard level channels matching a <pattern> (default: '*').",
            "SHARDNUMSUB [<shardchannel> ...]",
            "    Return the number of subscribers for the specified shard level channel(s)",
            "HELP",
            "    Print this help.",
        ];
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', lines.len() as i64));
        for line in lines {
            out.push(b'+');
            out.extend_from_slice(line.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    } else {
        resp::unknown_command(out, a);
    }
}
