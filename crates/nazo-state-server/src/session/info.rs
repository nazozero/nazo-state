use super::Waiters;
use crate::{engine::Engine, resp::Args, resp_codec::RespVersion};
use std::{fmt::Write as _, io};

pub(crate) fn run(
    db: &impl Engine,
    shared: &Waiters,
    a: Args<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let mut text = String::new();
    let section = |name: &[u8]| {
        a.len() == 1
            || a.tail(1).any(|s| {
                s.eq_ignore_ascii_case(name)
                    || s.eq_ignore_ascii_case(b"ALL")
                    || s.eq_ignore_ascii_case(b"DEFAULT")
            })
    };
    shared.clients.diagnostics.write_info(
        &mut text,
        crate::diagnostics::InfoSections {
            commands: section(b"COMMANDSTATS"),
            latency: section(b"LATENCYSTATS"),
            stats: section(b"STATS"),
        },
    );
    if section(b"STATS") {
        text.push_str(&shared.memory.stats());
    }
    if section(b"ERRORSTATS") {
        shared.clients.diagnostics.write_error_info(&mut text);
    }
    if section(b"MEMORY") {
        text.push_str(&shared.memory.info(db)?);
    }
    if section(b"SERVER") {
        let (id, port) = shared
            .server_info
            .get_or_init(|| (crate::identity::new(), 0));
        let _ = write!(
            text,
            "# Server\r\nnazo_version:{}\r\nredis_mode:{}\r\nprocess_id:{}\r\nrun_id:{}\r\ntcp_port:{}\r\n",
            env!("CARGO_PKG_VERSION"),
            if shared.sentinel_mode() {
                "sentinel"
            } else if shared.cluster_mode() {
                "cluster"
            } else {
                "standalone"
            },
            std::process::id(),
            id,
            port
        );
        text.push_str(&shared.shutdown.info());
    }
    #[cfg(feature = "sentinel")]
    if section(b"SENTINEL")
        && let Some(sentinel) = &shared.sentinel
    {
        text.push_str(&sentinel.info());
    }
    if section(b"CLUSTER") {
        let _ = write!(
            text,
            "# Cluster\r\ncluster_enabled:{}\r\n",
            u8::from(shared.cluster_mode())
        );
    }
    if section(b"KEYSPACE") && !shared.sentinel_mode() {
        let mut counts = std::collections::BTreeMap::<u64, usize>::new();
        db.visit_live_rows(&mut |key, _| {
            let id = if key.first() == Some(&255) {
                let Some(prefix) = key.get(1..9) else {
                    return Ok(());
                };
                u64::from_be_bytes(prefix.try_into().unwrap())
            } else {
                0
            };
            *counts.entry(id).or_default() += 1;
            Ok(())
        })?;
        text.push_str("# Keyspace\r\n");
        for (id, count) in counts {
            let _ = write!(text, "db{id}:keys={count}\r\n");
        }
    }
    if section(b"REPLICATION") && !shared.sentinel_mode() {
        #[cfg(feature = "replication")]
        {
            #[cfg(feature = "cluster")]
            let scoped = shared
                .cluster
                .as_ref()
                .and_then(|cluster| cluster.scoped_replication_info());
            #[cfg(not(feature = "cluster"))]
            let scoped: Option<String> = None;
            let mut replication = scoped
                .or_else(|| shared.follower.info())
                .unwrap_or_else(|| shared.primary.info());
            if replication.contains("master_failover_state:") {
                replication = replication.replace(
                    "master_failover_state:no-failover",
                    &format!("master_failover_state:{}", shared.failover.state()),
                );
            } else {
                replication.push_str(&format!(
                    "master_failover_state:{}\r\n",
                    shared.failover.state()
                ));
            }
            text.push_str(&replication);
        }
        #[cfg(not(feature = "replication"))]
        text.push_str("# Replication\r\nrole:master\r\nconnected_slaves:0\r\nmaster_repl_offset:0\r\nrepl_backlog_active:0\r\n");
    }
    if section(b"PERSISTENCE") && !shared.sentinel_mode() {
        text.push_str(&shared.persistence.info());
    }
    crate::client::text_reply(out, text.as_bytes(), version);
    Ok(())
}
