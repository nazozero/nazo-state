//! Shared limits for the Lua bridge and its RESP decoder.
pub(crate) const SCRIPT_VALUE_BYTES: usize = 1024 * 1024;
pub(crate) const SCRIPT_FRAME_BYTES: usize = SCRIPT_VALUE_BYTES + 64;
pub(crate) const SCRIPT_ITEMS: usize = 128;

pub(crate) const SCRIPT_COLLECTION_WORK: usize = 16_384;

/// Only the Lua binding chooses these policy values. Staged storage consumes
/// actual key admission and numeric bounds, not the origin of the request.
#[cfg(feature = "lua")]
pub(super) fn transaction_scope<'a>(
    declared: Option<crate::pipeline::DeclaredKeys<'a>>,
    database: u64,
) -> crate::pipeline::ScopePolicy<'a> {
    crate::pipeline::ScopePolicy {
        declared,
        value_bytes: SCRIPT_VALUE_BYTES,
        scan_work: SCRIPT_COLLECTION_WORK,
        database,
    }
}

#[cfg(feature = "lua")]
pub(super) fn queued_scope(
    args: crate::resp::Args<'_>,
    database: Option<nazo_state::DatabaseId>,
    selected: u64,
) -> crate::pipeline::ScopePolicy<'_> {
    transaction_scope(
        Some(crate::pipeline::DeclaredKeys::Queued {
            args,
            count: crate::scripting::eval_key_count(args).unwrap_or(0),
            database,
        }),
        selected,
    )
}

#[cfg(feature = "lua")]
pub(crate) const fn reply_limits() -> crate::commands::ReplyLimits {
    crate::commands::ReplyLimits {
        nodes: SCRIPT_ITEMS,
        value_bytes: SCRIPT_VALUE_BYTES,
        frame_bytes: SCRIPT_FRAME_BYTES,
    }
}

#[cfg(feature = "lua")]
pub(crate) const EXECUTION: crate::commands::ExecutionBudget =
    crate::commands::ExecutionBudget::Limited(&crate::commands::ExecutionLimits {
        collection_work: SCRIPT_COLLECTION_WORK,
        reply: reply_limits(),
        canonical_set_order: true,
        pattern_bytes: 1024,
        #[cfg(feature = "vector")]
        vector_work: 16 * 1024 * 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 16 * 1024 * 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(50),
        #[cfg(feature = "search")]
        aggregation_bytes: 4 * 1024 * 1024,
        #[cfg(feature = "search")]
        spelling_work: 1024 * 1024,
    });
