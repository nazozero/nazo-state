//! Strong reference for the restricted case of exactly one fixed member per
//! group. Key lookup and group operations address the same record, so there is
//! no duplicate deadline, captured generation, or reverse membership list.
//!
//! This is a simple layout specialization, not a new lifecycle algorithm. All
//! members were captured at generation zero and cannot be rebound. Therefore
//! a nonzero generation permanently invalidates that record. Invalidated
//! records remain physically resident, as in the other DomainStore components.

use crate::FixedBuildHasher;
use crate::cohort::{CohortMetrics, DomainStore, GenerationExhausted, Member};
use std::collections::HashMap;
use std::mem::size_of;

#[derive(Clone, Copy)]
struct Record {
    value: u64,
    deadline: Option<u64>,
    generation: u64,
}

impl Record {
    fn lease_live(&self, now: u64) -> bool {
        self.deadline.is_none_or(|deadline| now < deadline)
    }
}

pub struct SingletonDomain {
    index: HashMap<u64, usize, FixedBuildHasher>,
    /// The record at `group` is both that group's lease and its only member.
    records: Vec<Record>,
    group_writes: usize,
}

impl SingletonDomain {
    /// Exactly one member must exist for every group in `0..group_count`, and
    /// keys must be distinct. Input order need not match group order.
    pub fn new(members: &[Member], group_count: usize, deadline: Option<u64>) -> Self {
        assert!(group_count != 0, "at least one group is required");
        assert_eq!(
            members.len(),
            group_count,
            "singleton groups require exactly one member each"
        );
        let mut index =
            HashMap::with_capacity_and_hasher(members.len(), FixedBuildHasher { collide: false });
        let mut records = vec![None; group_count];
        for member in members {
            let slot = records
                .get_mut(member.group)
                .expect("group is outside the fixed domain");
            assert!(slot.is_none(), "duplicate singleton group");
            assert!(
                index.insert(member.key, member.group).is_none(),
                "duplicate member key"
            );
            *slot = Some(Record {
                value: member.value,
                deadline,
                generation: 0,
            });
        }
        Self {
            index,
            records: records
                .into_iter()
                .map(|record| record.expect("missing singleton member"))
                .collect(),
            group_writes: 0,
        }
    }
}

impl DomainStore for SingletonDomain {
    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        let record = &self.records[*self.index.get(&key)?];
        (record.generation == 0 && record.lease_live(now)).then_some(&record.value)
    }

    fn renew(&mut self, group: usize, deadline: Option<u64>, now: u64) -> bool {
        let record = &mut self.records[group];
        if !record.lease_live(now) {
            return false;
        }
        if record.deadline != deadline {
            record.deadline = deadline;
            self.group_writes += 1;
        }
        true
    }

    fn invalidate(&mut self, group: usize) -> Result<(), GenerationExhausted> {
        let record = &mut self.records[group];
        let next = record
            .generation
            .checked_add(1)
            .ok_or(GenerationExhausted)?;
        record.generation = next;
        self.group_writes += 1;
        Ok(())
    }

    fn generation(&self, group: usize) -> u64 {
        self.records[group].generation
    }

    fn resident_len(&self) -> usize {
        self.records.len()
    }

    fn metrics(&self) -> CohortMetrics {
        // The lifecycle fields have two semantic roles but one physical home.
        // Count their actual assignments once as group_writes; member_writes
        // and member_visits count no separate materialization. All record and
        // lease storage is included in record_allocation_bytes, not counted a
        // second time as group_allocation_bytes.
        CohortMetrics {
            resident_records: self.records.len(),
            groups: self.records.len(),
            key_index_capacity: self.index.capacity(),
            record_allocation_bytes: self.records.capacity() * size_of::<Record>(),
            group_allocation_bytes: 0,
            reverse_index_allocation_bytes: 0,
            member_writes: 0,
            member_visits: 0,
            group_writes: self.group_writes,
            group_indirections_per_record_hit: 0,
        }
    }

    fn reset_metrics(&mut self) {
        self.group_writes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cohort::{MaterializedDomain, SharedDomain};

    fn shuffled_members() -> [Member; 3] {
        [
            Member {
                key: u64::MAX,
                value: 30,
                group: 2,
            },
            Member {
                key: 0,
                value: 10,
                group: 0,
            },
            Member {
                key: 17,
                value: 20,
                group: 1,
            },
        ]
    }

    fn domains(members: &[Member], deadline: Option<u64>) -> Vec<Box<dyn DomainStore>> {
        let groups = members.len();
        vec![
            Box::new(SingletonDomain::new(members, groups, deadline)),
            Box::new(SharedDomain::new(members, groups, deadline)),
            Box::new(MaterializedDomain::new(members, groups, deadline)),
        ]
    }

    #[test]
    fn shuffled_input_exact_deadlines_and_post_invalidation_renewal() {
        for mut domain in domains(&shuffled_members(), Some(10)) {
            assert_eq!(domain.get(0, 0), Some(&10));
            assert_eq!(domain.get(17, 0), Some(&20));
            assert_eq!(domain.get(u64::MAX, 0), Some(&30));
            assert_eq!(domain.get(999, 0), None);
            assert!(domain.renew(2, Some(5), 4));
            assert_eq!(domain.get(u64::MAX, 4), Some(&30));
            assert_eq!(domain.get(u64::MAX, 5), None);
            assert!(!domain.renew(2, None, 5));
            assert!(domain.renew(0, Some(u64::MAX), 9));
            assert_eq!(domain.get(0, u64::MAX - 1), Some(&10));
            assert_eq!(domain.get(0, u64::MAX), None);
            assert!(domain.renew(1, None, 9));
            assert_eq!(domain.get(17, u64::MAX), Some(&20));
            domain.invalidate(1).unwrap();
            assert!(domain.renew(1, Some(u64::MAX), u64::MAX));
            assert_eq!(domain.get(17, 0), None);
            assert_eq!(domain.get(17, u64::MAX), None);
            assert_eq!(domain.generation(1), 1);
            assert!(!domain.renew(1, None, u64::MAX));
            domain.invalidate(1).unwrap();
            assert_eq!(domain.generation(1), 2);
            assert_eq!(domain.resident_len(), 3);
        }
    }

    #[test]
    fn shared_physical_fields_are_counted_once_and_overflow_is_atomic() {
        let mut domain = SingletonDomain::new(&shuffled_members(), 3, None);
        assert!(domain.renew(0, Some(100), 0));
        assert!(domain.renew(0, Some(100), 0));
        let metrics = domain.metrics();
        assert_eq!(metrics.group_writes, 1);
        assert_eq!(metrics.member_writes, 0);
        assert_eq!(metrics.member_visits, 0);
        assert_eq!(metrics.group_allocation_bytes, 0);
        assert_eq!(metrics.reverse_index_allocation_bytes, 0);
        assert_eq!(metrics.group_indirections_per_record_hit, 0);
        domain.invalidate(0).unwrap();
        assert_eq!(domain.metrics().group_writes, 2);
        domain.records[0].generation = u64::MAX;
        domain.reset_metrics();
        let before = domain.metrics();
        assert_eq!(domain.invalidate(0), Err(GenerationExhausted));
        assert_eq!(domain.generation(0), u64::MAX);
        assert_eq!(domain.metrics(), before);
        assert_eq!(domain.get(0, 0), None);
        assert_eq!(domain.get(17, u64::MAX), Some(&20));
        assert_eq!(domain.resident_len(), 3);
    }

    fn random(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = *state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    #[test]
    fn randomized_group_traces_match_independent_lifecycle_arrays() {
        const GROUPS: usize = 17;
        let members: Vec<_> = (0..GROUPS)
            .map(|slot| {
                let group = (slot * 7) % GROUPS;
                Member {
                    key: (group as u64).wrapping_mul(0xd6e8_feb8_6659_fd93),
                    value: 100 + group as u64,
                    group,
                }
            })
            .collect();
        for seed in [0, 0x5196_1e70, u64::MAX] {
            let mut rng = seed;
            let mut stores = domains(&members, None);
            let mut deadlines = [None; GROUPS];
            let mut generations = [0_u64; GROUPS];
            let mut now: u64 = 0;
            for step in 0..4096 {
                let group = random(&mut rng) as usize % GROUPS;
                let action = random(&mut rng) % 10;
                if step == 4000 {
                    now = u64::MAX - 1;
                } else if step == 4032 {
                    now = u64::MAX;
                }
                if action <= 6 {
                    let deadline = match random(&mut rng) % 6 {
                        0 => None,
                        1 => Some(u64::MAX),
                        2 if group < 4 && step > 2000 => Some(now),
                        3 if group < 4 && step > 2000 => Some(now.saturating_sub(1)),
                        _ => Some(now.saturating_add(1000 + random(&mut rng) % 1000)),
                    };
                    let expected = match deadlines[group] {
                        Some(deadline) => now < deadline,
                        None => true,
                    };
                    for store in &mut stores {
                        assert_eq!(
                            store.renew(group, deadline, now),
                            expected,
                            "seed={seed}, step={step}, group={group}"
                        );
                    }
                    if expected {
                        deadlines[group] = deadline;
                    }
                } else if action == 7 && (4..9).contains(&group) && step > 2500 {
                    generations[group] += 1;
                    for store in &mut stores {
                        store.invalidate(group).unwrap();
                    }
                } else if action == 8 {
                    now = now.saturating_add(1);
                } else {
                    for store in &mut stores {
                        store.reset_metrics();
                    }
                }
                // Most groups remain valid for most of the trace. Restricting
                // early expiry/invalidation to selected groups prevents the
                // random test from degenerating to all-None comparisons.
                for member in &members {
                    for at in [now, u64::MAX] {
                        let live = match deadlines[member.group] {
                            Some(deadline) => at < deadline,
                            None => true,
                        };
                        let expected =
                            (generations[member.group] == 0 && live).then_some(member.value);
                        for store in &stores {
                            assert_eq!(
                                store.get(member.key, at).copied(),
                                expected,
                                "seed={seed}, step={step}, group={}, at={at}",
                                member.group,
                            );
                            assert_eq!(store.generation(member.group), generations[member.group]);
                            assert_eq!(store.resident_len(), GROUPS);
                        }
                    }
                }
            }
        }
    }

    #[test]
    #[should_panic(expected = "duplicate singleton group")]
    fn rejects_two_members_in_one_singleton_group() {
        let mut members = shuffled_members();
        members[0].group = members[1].group;
        SingletonDomain::new(&members, 3, None);
    }
}
