// Reuse the round-six Inline contract suite against the changed writer-admission
// control. This is new admission validation for Parked, not new benchmark data
// or a claim that these inherited tests were authored in round seven.
mod local_frontier_inline {
    pub use minimum_coordination_controls::parked::{Change, Store};
}

include!("../../../local-frontier/inline-prototype/tests/contracts.rs");
