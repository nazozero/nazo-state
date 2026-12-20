use super::{
    Cluster, Engine, Pending, State, fail,
    pending::{Effect, StateSource},
    resp,
};
use std::{
    io,
    net::SocketAddr,
    time::{Duration, SystemTime},
};

pub(super) fn has_keys(read: &dyn nazo_state::TransactionRead) -> io::Result<bool> {
    let mut occupied = false;
    read.visit_stored_keys(&mut |physical| {
        occupied |= nazo_state::DatabaseId(0).logical_key(physical).is_some();
        Ok(())
    })?;
    Ok(occupied)
}

impl State {
    pub(super) fn is_forgotten(&self, id: &str) -> bool {
        self.forgotten
            .get(id)
            .is_some_and(|until| *until > SystemTime::now())
    }
}

impl Cluster {
    pub(super) fn forget(&self, raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        let id = String::from_utf8_lossy(raw);
        let source = self.state_source();
        let mut s = source.lock().unwrap();
        s.check_persistence()?;
        if id == s.own.id {
            fail(out, "I tried hard but I can't forget myself...");
        } else if s.own.master.as_deref() == Some(id.as_ref()) {
            fail(out, "Can't forget my master!");
        } else if let Some(node) = s.nodes.remove(id.as_ref()) {
            s.seeds
                .remove(&SocketAddr::new(node.address.ip(), node.bus));
            s.importing.retain(|_, peer| *peer != id);
            s.migrating.retain(|_, peer| *peer != id);
            s.reports.remove(id.as_ref());
            for reports in s.reports.values_mut() {
                reports.remove(id.as_ref());
            }
            if let Some((_, votes, _)) = &mut s.election {
                votes.remove(id.as_ref());
            }
            let now = SystemTime::now();
            s.forgotten.retain(|_, until| *until > now);
            s.forgotten.insert(node.id, now + Duration::from_secs(60));
            self.save(&mut s)?;
            drop(s);
            if !self.defer_effect(|| Effect::Forget(id.to_string())) {
                self.links.disconnect(Some(&id));
            }
            out.extend_from_slice(resp::OK);
        } else if s.is_forgotten(&id) {
            out.extend_from_slice(resp::OK);
        } else {
            fail(
                out,
                &format!("Unknown node {}", id.replace(['\r', '\n'], " ")),
            );
        }
        Ok(())
    }

    pub(super) fn reset(
        &self,
        db: &impl Engine,
        mode: Option<&[u8]>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mode = mode.unwrap_or(b"SOFT");
        let hard = mode.eq_ignore_ascii_case(b"HARD");
        if !hard && !mode.eq_ignore_ascii_case(b"SOFT") {
            fail(out, "syntax error");
            return Ok(());
        }
        // Exclusive command admission keeps role transitions and upstream
        // apply out while storage is accessed without the routing mutex.
        let source = self.state_source();
        let replica = {
            let s = source.lock().unwrap();
            s.check_persistence()?;
            s.own.master.is_some()
        };
        if replica && matches!(source, StateSource::Shared(_)) {
            // As in EXEC, prepare the configuration under storage -> topology
            // locks. A failed prepare must leave the replica data intact.
            let role = self.follower.role_view();
            let pending = crate::keyspace::flush_with(db, None, || {
                let mut pending = Pending::begin(self, role)?;
                self.reset_membership(hard)?;
                pending.prepare()?;
                Ok(pending)
            })?;
            pending.publish(db)?.finish()?;
        } else {
            if replica {
                db.flush(None)?;
            } else if db.command_scope(|read| Ok((Vec::new(), has_keys(read)?)))? {
                fail(
                    out,
                    "CLUSTER RESET can't be called with master nodes containing keys",
                );
                return Ok(());
            }
            self.reset_membership(hard)?;
        }
        out.extend_from_slice(resp::OK);
        Ok(())
    }

    fn reset_membership(&self, hard: bool) -> io::Result<()> {
        let secret = State::new_secret()?;
        let source = self.state_source();
        let mut s = source.lock().unwrap();
        s.check_persistence()?;
        let replica = s.own.master.take().is_some();
        s.nodes.clear();
        s.released_task = None;
        s.seeds.clear();
        s.importing.clear();
        s.migrating.clear();
        s.unclaimed.clear();
        s.reports.clear();
        s.election = None;
        s.manual = None;
        s.paused_until = None;
        s.paused_offset = None;
        s.internal_secret = secret;
        s.own.slots.fill(0);
        if hard {
            s.own.id = crate::identity::new();
            s.own.shard_id = crate::identity::new();
            s.own.epoch = 0;
            s.epoch = 0;
            s.voted_epoch = 0;
        }
        self.save(&mut s)?;
        drop(s);
        if !self.defer_effect(|| Effect::Reset) {
            self.links.disconnect(None);
        }
        if replica {
            self.configure_follower(None)?;
        }
        Ok(())
    }
}
