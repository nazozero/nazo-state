//! Majority votes persist before acknowledgement. Promotion preserves applied data.
use super::{Cluster, bus};
use std::{
    collections::BTreeSet,
    io,
    time::{Duration, Instant},
};
impl Cluster {
    pub(super) fn vote(&self, sender: &str, epoch: u64, force: bool) -> io::Result<bool> {
        let mut state = self.state.lock().unwrap();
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
        let mut state = self.state.lock().unwrap();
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
    pub(super) fn promote(&self) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        let Some((epoch, _, _)) = state.election.take() else {
            return Ok(());
        };
        let Some(master) = state
            .own
            .master
            .as_ref()
            .and_then(|id| state.nodes.get(id))
            .cloned()
        else {
            return Ok(());
        };
        state.own.master = None;
        state.own.slots = master.slots;
        state.own.epoch = epoch;
        state.epoch = state.epoch.max(epoch);
        self.save(&mut state)?;
        drop(state);
        self.follower.configure(None)?;
        bus::broadcast(self, 1, &[], false)
    }
    pub(super) fn progress(&self) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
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
        if parent_failed {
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
            .is_some_and(|(_, votes, _)| votes.len() >= quorum);
        drop(state);
        for id in failed {
            bus::broadcast(self, 3, id.as_bytes(), false)?;
        }
        if request {
            bus::broadcast(self, 5, &[], false)?;
        }
        if promote {
            self.promote()?;
        }
        Ok(())
    }
}
