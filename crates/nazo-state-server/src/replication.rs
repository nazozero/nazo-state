//! Replica synchronization, failover and downstream command effects.
pub(crate) mod effects;
pub(crate) mod failover;
pub(crate) mod follower;
pub(crate) mod primary;

pub(super) fn changes_role(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"REPLICAOF") || word.eq_ignore_ascii_case(b"SLAVEOF")
}
