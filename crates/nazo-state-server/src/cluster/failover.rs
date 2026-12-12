//! Majority votes persist before acknowledgement. Promotion preserves applied data.
use super::{Cluster, bus, pending::StateSource};
use std::{
    collections::BTreeSet,
    io,
    sync::Arc,
    time::{Duration, Instant},
};
// A permission names the exact election checked by its caller. TAKEOVER is
// deliberately separate from a quorum-authorized promotion.
pub(super) enum Promotion {
    Quorum(u64),
    Takeover(u64),
}
pub(crate) struct Pause {
    cluster: Arc<Cluster>,
    poll_at: Instant,
}
impl Pause {
    pub(crate) fn deadline(&self) -> Instant {
        self.poll_at
    }
    pub(crate) fn poll(&mut self) -> bool {
        if !self.cluster.paused() {
            return true;
        }
        self.poll_at = Instant::now() + Duration::from_millis(2);
        false
    }
}
impl Cluster {
    pub(crate) fn paused(&self) -> bool {
        self.state_source()
            .lock()
            .unwrap()
            .paused_until
            .is_some_and(|until| until > Instant::now())
    }
    pub(crate) fn wait(self: &Arc<Self>) -> Pause {
        Pause {
            cluster: self.clone(),
            poll_at: Instant::now() + Duration::from_millis(2),
        }
    }
    pub(super) fn pause_for(&self, replica: &str) {
        self.primary.pause_barrier(|offset| {
            let source = self.state_source();
            let mut state = source.lock().unwrap();
            if state.own.master.is_none()
                && state
                    .nodes
                    .get(replica)
                    .is_some_and(|node| node.master.as_deref() == Some(&state.own.id))
            {
                state.paused_until = Some(Instant::now() + Duration::from_secs(10));
                state.paused_offset = Some(offset);
            }
        });
    }
    pub(super) fn vote(&self, sender: &str, epoch: u64, force: bool) -> io::Result<bool> {
        let source = self.state_source();
        let mut state = source.lock().unwrap();
        let eligible = state.own.master.is_none() && state.own.slots.iter().any(|b| *b != 0);
        let failed = state
            .nodes
            .get(sender)
            .and_then(|node| node.master.as_ref())
            .and_then(|id| state.nodes.get(id))
            .is_some_and(|master| master.failed);
        if !eligible || epoch <= state.voted_epoch || (!force && !failed) {
            return Ok(false);
        }
        state.voted_epoch = epoch;
        state.epoch = state.epoch.max(epoch);
        self.save(&mut state)?;
        Ok(true)
    }
    pub(super) fn voted(&self, sender: &str, epoch: u64) {
        let source = self.state_source();
        let mut state = source.lock().unwrap();
        let eligible = state
            .nodes
            .get(sender)
            .is_some_and(|node| node.master.is_none() && node.slots.iter().any(|b| *b != 0));
        if eligible
            && let Some((requested, votes, _)) = state.election.as_mut()
            && *requested == epoch
        {
            votes.insert(sender.to_owned());
        }
    }
    pub(super) fn promote(&self, permission: Promotion) -> io::Result<()> {
        if self.promote_local(permission)? {
            bus::broadcast(self, 1, &[], false)?;
        }
        Ok(())
    }
    /// Finish local role publication before a background owner reopens service
    /// admission. Command/EXEC callers already own admission and must not enter
    /// the background boundary again.
    fn promote_local(&self, permission: Promotion) -> io::Result<bool> {
        let source = self.state_source();
        // This owner outlives the state lock on every error/unwind. A private
        // Pending draft has its own publication owner and must not fence the
        // shared routing state when that draft is rolled back.
        let mut publication = bus::RoutingPublication {
            cluster: self,
            armed: false,
        };
        let mut state = source.lock().unwrap();
        state.check_persistence()?;
        let (expected_epoch, require_quorum) = match permission {
            Promotion::Quorum(epoch) => (epoch, true),
            Promotion::Takeover(epoch) => (epoch, false),
        };
        let Some((epoch, votes, _)) = state.election.as_ref() else {
            return Ok(false);
        };
        if *epoch != expected_epoch || *epoch < state.epoch {
            return Ok(false);
        }
        if require_quorum {
            // Draining admitted work can outlive the manual election's deadline.
            // Apply the same expiration rule as progress, after identifying
            // this exact election so a stale permission cannot clear a newer
            // one. TAKEOVER remains a separate, already exclusive permission.
            if state
                .manual
                .as_ref()
                .is_some_and(|manual| manual.deadline <= Instant::now())
            {
                state.manual = None;
                state.election = None;
                return Ok(false);
            }
            // Membership can change after progress made its decision. Count
            // only voters still eligible in the same view used for quorum.
            let granted = votes
                .iter()
                .filter(|id| {
                    state.nodes.get(*id).is_some_and(|node| {
                        node.master.is_none() && node.slots.iter().any(|byte| *byte != 0)
                    })
                })
                .count();
            if granted < state.quorum() {
                return Ok(false);
            }
        }
        let (epoch, _, _) = state.election.take().unwrap();
        let Some(master) = state
            .own
            .master
            .as_ref()
            .and_then(|id| state.nodes.get(id))
            .cloned()
        else {
            return Ok(false);
        };
        publication.armed = matches!(&source, StateSource::Shared(_));
        state.own.master = None;
        state.own.slots = master.slots;
        state.own.epoch = epoch;
        state.manual = None;
        state.paused_until = None;
        state.paused_offset = None;
        state.epoch = state.epoch.max(epoch);
        self.save(&mut state)?;
        drop(state);
        self.configure_follower(None)?;
        publication.armed = false;
        Ok(true)
    }
    pub(super) fn progress(&self) -> io::Result<()> {
        let offset = self.follower.offset();
        let connected = self.follower.connected();
        let source = self.state_source();
        let mut state = source.lock().unwrap();
        state.check_persistence()?;
        if state
            .manual
            .as_ref()
            .is_some_and(|manual| manual.deadline <= Instant::now())
        {
            state.manual = None;
            state.election = None;
        }
        let quorum = state.quorum();
        let own_master = state.own.master.is_none() && state.own.slots.iter().any(|b| *b != 0);
        let failed = state
            .nodes
            .values()
            .filter(|node| {
                !node.failed && node.last.elapsed() > self.timeout && {
                    let reports = state.reports.get(&node.id).map_or(0, BTreeSet::len);
                    reports + usize::from(own_master) >= quorum
                }
            })
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        for id in &failed {
            state.nodes.get_mut(id).unwrap().failed = true;
        }
        let parent_failed = state
            .own
            .master
            .as_ref()
            .and_then(|id| state.nodes.get(id))
            .is_some_and(|node| node.failed);
        let mut request = false;
        // The applied cursor can advance past the barrier through heartbeat and
        // GETACK bytes. Every byte up to the paused master's cursor must commit.
        let manual_ready = connected
            && state
                .manual
                .as_ref()
                .and_then(|manual| manual.master_offset)
                .is_some_and(|target| offset >= target);
        if parent_failed || manual_ready {
            let retry = state.election.as_ref().is_none_or(|(_, _, started)| {
                started.elapsed() > self.timeout + Duration::from_millis(500)
            });
            if retry {
                state.epoch += 1;
                let epoch = state.epoch;
                state.election = Some((epoch, BTreeSet::new(), Instant::now()));
                request = true;
                self.save(&mut state)?;
            }
        }
        let promote = state
            .election
            .as_ref()
            .and_then(|(epoch, votes, _)| (votes.len() >= quorum).then_some(*epoch));
        drop(state);
        for id in failed {
            bus::broadcast(self, 3, id.as_bytes(), false)?;
        }
        if request {
            bus::broadcast(self, 5, &[], manual_ready)?;
        }
        if let Some(epoch) = promote {
            #[cfg(test)]
            super::election_tests::after_progress_decision();
            // Only an actual background promotion decision pays for the drain.
            // Recheck epoch, voter eligibility and quorum after admitted work
            // has finished; none of the earlier decision is a live permission.
            let promoted = self
                .follower
                .with_service_transition(|| self.promote_local(Promotion::Quorum(epoch)))?;
            if promoted {
                // Peer I/O cannot hold local admission closed after the local
                // role, native expiry mode and durable routing are consistent.
                bus::broadcast(self, 1, &[], false)?;
            }
        }
        Ok(())
    }
}
