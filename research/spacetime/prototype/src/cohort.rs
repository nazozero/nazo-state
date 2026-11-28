//! A deliberately restricted shared-lease / generation experiment.
//!
//! Membership is fixed at construction. These are known mechanisms, not a new
//! concurrency or storage algorithm. Neither implementation frees invalidated
//! records early: logical invalidation and physical reclamation remain distinct.

use crate::FixedBuildHasher;
use std::collections::HashMap;
use std::mem::size_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: u64,
    pub value: u64,
    pub group: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerationExhausted;

/// Known Vec capacities, not allocator/RSS measurements. HashMap capacity is
/// reported separately because its control-byte/bucket layout is opaque here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CohortMetrics {
    pub resident_records: usize,
    pub groups: usize,
    pub key_index_capacity: usize,
    pub record_allocation_bytes: usize,
    pub group_allocation_bytes: usize,
    pub reverse_index_allocation_bytes: usize,
    /// Per-member lifecycle fields actually assigned since reset_metrics.
    pub member_writes: usize,
    /// Member records visited by renew/invalidate, including unchanged fields.
    pub member_visits: usize,
    /// Group deadline/generation fields actually assigned since reset_metrics.
    pub group_writes: usize,
    /// Additional group-record dereferences after a successful key-index lookup.
    /// Both implementations also have the common key-index -> record indirection.
    pub group_indirections_per_record_hit: usize,
}

/// Exact API shared by both implementations.
///
/// A finite lease is live iff now < deadline. Renew requires the current lease
/// to be live, and may shorten it into the past. Invalidation increments the
/// group's generation without changing its lease. Renewing the now-empty newer
/// generation can succeed, but cannot revive its old members. Membership cannot
/// be changed or rebound through this API. There is no claim about O(1)
/// invalidation of an arbitrary subset not already represented as a group.
pub trait DomainStore {
    fn get(&self, key: u64, now: u64) -> Option<&u64>;
    fn renew(&mut self, group: usize, deadline: Option<u64>, now: u64) -> bool;
    fn invalidate(&mut self, group: usize) -> Result<(), GenerationExhausted>;
    fn generation(&self, group: usize) -> u64;
    fn resident_len(&self) -> usize;
    fn metrics(&self) -> CohortMetrics;
    fn reset_metrics(&mut self);
}

#[derive(Clone, Copy)]
struct Lease {
    deadline: Option<u64>,
    generation: u64,
}

impl Lease {
    fn new(deadline: Option<u64>) -> Self {
        Self {
            deadline,
            generation: 0,
        }
    }

    fn live(self, now: u64) -> bool {
        self.deadline.is_none_or(|deadline| now < deadline)
    }
}

type KeyIndex = HashMap<u64, usize, FixedBuildHasher>;

fn key_index(capacity: usize) -> KeyIndex {
    HashMap::with_capacity_and_hasher(capacity, FixedBuildHasher { collide: false })
}

#[derive(Default)]
struct Counters {
    member_writes: usize,
    member_visits: usize,
    group_writes: usize,
}

struct SharedMember {
    value: u64,
    group: usize,
}

pub struct SharedDomain {
    index: KeyIndex,
    records: Vec<SharedMember>,
    groups: Vec<Lease>,
    counters: Counters,
}

impl SharedDomain {
    /// All keys must be distinct and every member group must be in 0..group_count.
    /// Construction copies the specified u64 payloads into owned native records.
    pub fn new(members: &[Member], group_count: usize, deadline: Option<u64>) -> Self {
        assert!(group_count != 0, "at least one group is required");
        let mut index = key_index(members.len());
        let mut records = Vec::with_capacity(members.len());
        for member in members {
            assert!(
                member.group < group_count,
                "group is outside the fixed domain"
            );
            assert!(
                index.insert(member.key, records.len()).is_none(),
                "duplicate member key"
            );
            records.push(SharedMember {
                value: member.value,
                group: member.group,
            });
        }
        Self {
            index,
            records,
            groups: vec![Lease::new(deadline); group_count],
            counters: Counters::default(),
        }
    }
}

impl DomainStore for SharedDomain {
    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        let record = &self.records[*self.index.get(&key)?];
        let group = self.groups[record.group];
        // All members are created in generation zero; this fixed-membership API
        // cannot rebind them, so a captured generation per member is redundant.
        (group.generation == 0 && group.live(now)).then_some(&record.value)
    }

    fn renew(&mut self, group: usize, deadline: Option<u64>, now: u64) -> bool {
        let group = &mut self.groups[group];
        if !group.live(now) {
            return false;
        }
        if group.deadline != deadline {
            group.deadline = deadline;
            self.counters.group_writes += 1;
        }
        true
    }

    fn invalidate(&mut self, group: usize) -> Result<(), GenerationExhausted> {
        let group = &mut self.groups[group];
        let next = group.generation.checked_add(1).ok_or(GenerationExhausted)?;
        group.generation = next;
        self.counters.group_writes += 1;
        Ok(())
    }

    fn generation(&self, group: usize) -> u64 {
        self.groups[group].generation
    }

    fn resident_len(&self) -> usize {
        self.records.len()
    }

    fn metrics(&self) -> CohortMetrics {
        CohortMetrics {
            resident_records: self.records.len(),
            groups: self.groups.len(),
            key_index_capacity: self.index.capacity(),
            record_allocation_bytes: self.records.capacity() * size_of::<SharedMember>(),
            group_allocation_bytes: self.groups.capacity() * size_of::<Lease>(),
            reverse_index_allocation_bytes: 0,
            member_writes: self.counters.member_writes,
            member_visits: self.counters.member_visits,
            group_writes: self.counters.group_writes,
            group_indirections_per_record_hit: 1,
        }
    }

    fn reset_metrics(&mut self) {
        self.counters = Counters::default();
    }
}

struct MaterializedMember {
    value: u64,
    deadline: Option<u64>,
    valid: bool,
}

struct MaterializedGroup {
    lease: Lease,
    members: Vec<usize>,
}

pub struct MaterializedDomain {
    index: KeyIndex,
    records: Vec<MaterializedMember>,
    groups: Vec<MaterializedGroup>,
    counters: Counters,
}

impl MaterializedDomain {
    /// Same fixed input contract as SharedDomain. The reverse index is built here
    /// and its allocation/cost is included in setup, not hidden in the workload.
    pub fn new(members: &[Member], group_count: usize, deadline: Option<u64>) -> Self {
        assert!(group_count != 0, "at least one group is required");
        let mut counts = vec![0usize; group_count];
        for member in members {
            assert!(
                member.group < group_count,
                "group is outside the fixed domain"
            );
            counts[member.group] += 1;
        }
        let mut groups: Vec<_> = counts
            .into_iter()
            .map(|count| MaterializedGroup {
                lease: Lease::new(deadline),
                members: Vec::with_capacity(count),
            })
            .collect();
        let mut index = key_index(members.len());
        let mut records = Vec::with_capacity(members.len());
        for member in members {
            let slot = records.len();
            assert!(
                index.insert(member.key, slot).is_none(),
                "duplicate member key"
            );
            records.push(MaterializedMember {
                value: member.value,
                deadline,
                valid: true,
            });
            groups[member.group].members.push(slot);
        }
        Self {
            index,
            records,
            groups,
            counters: Counters::default(),
        }
    }
}

impl DomainStore for MaterializedDomain {
    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        let record = &self.records[*self.index.get(&key)?];
        (record.valid && record.deadline.is_none_or(|deadline| now < deadline))
            .then_some(&record.value)
    }

    fn renew(&mut self, group: usize, deadline: Option<u64>, now: u64) -> bool {
        let group = &mut self.groups[group];
        if !group.lease.live(now) {
            return false;
        }
        if group.lease.deadline == deadline {
            return true;
        }
        group.lease.deadline = deadline;
        self.counters.group_writes += 1;
        // Fixed membership was captured at generation zero. After invalidation
        // no current member remains, so there is no reason to revisit the list.
        if group.lease.generation == 0 {
            for &slot in &group.members {
                let record = &mut self.records[slot];
                self.counters.member_visits += 1;
                record.deadline = deadline;
                self.counters.member_writes += 1;
            }
        }
        true
    }

    fn invalidate(&mut self, group: usize) -> Result<(), GenerationExhausted> {
        let group = &mut self.groups[group];
        let previous = group.lease.generation;
        let next = previous.checked_add(1).ok_or(GenerationExhausted)?;
        // Overflow is checked before mutating any member or group field.
        group.lease.generation = next;
        self.counters.group_writes += 1;
        if previous == 0 {
            for &slot in &group.members {
                self.records[slot].valid = false;
                self.counters.member_visits += 1;
                self.counters.member_writes += 1;
            }
        }
        Ok(())
    }

    fn generation(&self, group: usize) -> u64 {
        self.groups[group].lease.generation
    }

    fn resident_len(&self) -> usize {
        self.records.len()
    }

    fn metrics(&self) -> CohortMetrics {
        CohortMetrics {
            resident_records: self.records.len(),
            groups: self.groups.len(),
            key_index_capacity: self.index.capacity(),
            record_allocation_bytes: self.records.capacity() * size_of::<MaterializedMember>(),
            group_allocation_bytes: self.groups.capacity() * size_of::<MaterializedGroup>(),
            reverse_index_allocation_bytes: self
                .groups
                .iter()
                .map(|group| group.members.capacity() * size_of::<usize>())
                .sum(),
            member_writes: self.counters.member_writes,
            member_visits: self.counters.member_visits,
            group_writes: self.counters.group_writes,
            group_indirections_per_record_hit: 0,
        }
    }

    fn reset_metrics(&mut self) {
        self.counters = Counters::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn members() -> [Member; 4] {
        [
            Member {
                key: 91,
                value: 1,
                group: 0,
            },
            Member {
                key: u64::MAX,
                value: 2,
                group: 1,
            },
            Member {
                key: 7,
                value: 3,
                group: 0,
            },
            Member {
                key: 0,
                value: 4,
                group: 1,
            },
        ]
    }

    fn domains(deadline: Option<u64>) -> Vec<Box<dyn DomainStore>> {
        vec![
            Box::new(SharedDomain::new(&members(), 2, deadline)),
            Box::new(MaterializedDomain::new(&members(), 2, deadline)),
        ]
    }

    #[test]
    fn renewal_changes_only_the_known_group_with_exact_boundaries() {
        for mut domain in domains(Some(10)) {
            assert!(domain.renew(0, Some(20), 9));
            assert_eq!(domain.get(91, 19), Some(&1));
            assert_eq!(domain.get(7, 20), None);
            assert_eq!(domain.get(u64::MAX, 10), None);
            assert!(!domain.renew(1, Some(30), 10));
            assert_eq!(domain.get(999, 0), None);
            assert_eq!(domain.resident_len(), 4);
        }
    }

    #[test]
    fn invalidation_then_renewal_never_revives_old_members() {
        for mut domain in domains(Some(100)) {
            domain.invalidate(0).unwrap();
            assert_eq!(domain.generation(0), 1);
            assert!(domain.renew(0, Some(200), 1));
            assert_eq!(domain.get(91, 1), None);
            assert_eq!(domain.get(7, 1), None);
            assert_eq!(domain.get(u64::MAX, 1), Some(&2));
            domain.invalidate(0).unwrap();
            assert!(domain.renew(0, None, 1));
            assert_eq!(domain.generation(0), 2);
            assert_eq!(domain.get(91, u64::MAX), None);
            assert_eq!(domain.resident_len(), 4);
        }
    }

    #[test]
    fn maximum_deadline_is_finite_and_none_is_infinite() {
        for mut domain in domains(Some(u64::MAX)) {
            assert_eq!(domain.get(91, u64::MAX - 1), Some(&1));
            assert_eq!(domain.get(91, u64::MAX), None);
            assert!(!domain.renew(0, None, u64::MAX));
        }
        for mut domain in domains(None) {
            assert_eq!(domain.get(91, u64::MAX), Some(&1));
            assert!(domain.renew(0, Some(u64::MAX), u64::MAX));
            assert_eq!(domain.get(91, u64::MAX), None);
        }
    }

    #[test]
    fn exhausted_generation_does_not_wrap_or_partially_mutate() {
        let mut shared = SharedDomain::new(&members(), 2, None);
        let mut materialized = MaterializedDomain::new(&members(), 2, None);
        shared.invalidate(0).unwrap();
        materialized.invalidate(0).unwrap();
        // Represent the reachable state after many additional invalidations:
        // fixed old members are already invalid, and the counter is now full.
        shared.groups[0].generation = u64::MAX;
        materialized.groups[0].lease.generation = u64::MAX;
        for domain in [&mut shared as &mut dyn DomainStore, &mut materialized] {
            domain.reset_metrics();
            let before = domain.metrics();
            assert_eq!(domain.invalidate(0), Err(GenerationExhausted));
            assert_eq!(domain.generation(0), u64::MAX);
            assert_eq!(domain.metrics(), before);
            assert_eq!(domain.get(91, 0), None);
            assert_eq!(domain.get(u64::MAX, 0), Some(&2));
        }
    }

    #[test]
    fn modeled_traces_preserve_lease_generation_and_value_equivalence() {
        let input = members();
        let mut shared = SharedDomain::new(&input, 2, Some(10_000));
        let mut materialized = MaterializedDomain::new(&input, 2, Some(10_000));
        // Mathematical oracle: group deadlines and monotonically increasing
        // generations. Fixed input members all captured generation zero.
        let mut deadlines = [Some(10_000); 2];
        let mut generations = [0u64; 2];
        let mut random = 0x8df6_4914_1b92_7ed5u64;
        let mut now = 0;
        for step in 0..2000 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let group = (random as usize) & 1;
            // Keep both groups active for a substantial prefix, then invalidate
            // just one. Otherwise a few random invalidations would make nearly
            // every subsequent read comparison a trivial None == None check.
            if step == 1500 {
                shared.invalidate(0).unwrap();
                materialized.invalidate(0).unwrap();
                generations[0] += 1;
            }
            match (random >> 16) % 3 {
                0 => now += 1,
                _ => {
                    let deadline = match (random >> 24) % 3 {
                        0 => None,
                        1 => Some(u64::MAX),
                        _ => Some(now + 1000),
                    };
                    let expected = deadlines[group].is_none_or(|deadline| now < deadline);
                    assert_eq!(shared.renew(group, deadline, now), expected);
                    assert_eq!(materialized.renew(group, deadline, now), expected);
                    if expected {
                        deadlines[group] = deadline;
                    }
                }
            }
            for member in input {
                let expected = (generations[member.group] == 0
                    && deadlines[member.group].is_none_or(|deadline| now < deadline))
                .then_some(member.value);
                assert_eq!(shared.get(member.key, now).copied(), expected);
                assert_eq!(materialized.get(member.key, now).copied(), expected);
                assert_eq!(shared.generation(member.group), generations[member.group]);
                assert_eq!(
                    materialized.generation(member.group),
                    generations[member.group]
                );
            }
        }
    }

    #[test]
    fn counters_expose_materialization_work_and_retained_storage() {
        let mut shared = SharedDomain::new(&members(), 2, Some(10));
        let mut materialized = MaterializedDomain::new(&members(), 2, Some(10));
        assert!(shared.renew(0, Some(20), 1));
        assert!(materialized.renew(0, Some(20), 1));
        assert_eq!(shared.metrics().member_writes, 0);
        assert_eq!(materialized.metrics().member_writes, 2);
        shared.reset_metrics();
        materialized.reset_metrics();
        shared.invalidate(0).unwrap();
        materialized.invalidate(0).unwrap();
        assert_eq!(shared.metrics().member_writes, 0);
        assert_eq!(materialized.metrics().member_writes, 2);
        assert_eq!(shared.resident_len(), 4);
        assert_eq!(materialized.resident_len(), 4);
    }

    #[test]
    fn singleton_groups_do_not_amortize_member_updates() {
        let input: Vec<_> = (0..16)
            .map(|group| Member {
                key: 91 + group as u64 * 17,
                value: group as u64,
                group,
            })
            .collect();
        let mut shared = SharedDomain::new(&input, 16, Some(10));
        let mut materialized = MaterializedDomain::new(&input, 16, Some(10));
        assert!(shared.renew(7, Some(20), 0));
        assert!(materialized.renew(7, Some(20), 0));
        assert_eq!(shared.metrics().member_writes, 0);
        assert_eq!(materialized.metrics().member_writes, 1);
        for member in &input {
            let expected = (member.group == 7).then_some(member.value);
            assert_eq!(shared.get(member.key, 15).copied(), expected);
            assert_eq!(materialized.get(member.key, 15).copied(), expected);
        }
        shared.invalidate(7).unwrap();
        materialized.invalidate(7).unwrap();
        assert_eq!(shared.get(input[7].key, 15), None);
        assert_eq!(materialized.get(input[7].key, 15), None);
        assert_eq!(shared.resident_len(), 16);
        assert_eq!(materialized.resident_len(), 16);
    }
}
