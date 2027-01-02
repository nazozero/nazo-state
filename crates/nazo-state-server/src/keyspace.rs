use crate::engine::Engine;
use nazo_state::{Change, DatabaseId};
use std::io;

/// Replace both logical namespaces in one commit. Reserved module rows are
/// outside every database and are handled separately from user keys.
pub(super) fn swap<E: Engine + ?Sized>(
    engine: &E,
    first: DatabaseId,
    second: DatabaseId,
) -> io::Result<()> {
    if first == second {
        return Ok(());
    }
    let _tracking = crate::client::tracking::ignore();
    // Reading both namespaces to stage an exchange is not a client access.
    let _peek = nazo_state::AccessNoTouch::enter();
    let changed = engine.command_scope(|read| {
        let mut logical = std::collections::BTreeSet::new();
        read.visit_live_types(&mut |physical, _| {
            if let Some(key) = first
                .logical_key(physical)
                .or_else(|| second.logical_key(physical))
            {
                logical.insert(key.to_vec());
            }
            Ok(())
        })?;
        let mut edits = Vec::with_capacity(logical.len().saturating_mul(2));
        let mut changed = Vec::new();
        for logical in logical {
            let first = first.with_key(&logical, <[u8]>::to_vec);
            let second = second.with_key(&logical, <[u8]>::to_vec);
            let row_first = read.try_entry(&first)?;
            let row_second = read.try_entry(&second)?;
            for (key, row) in [(first, row_second), (second, row_first)] {
                let change = match row {
                    Some(row) => nazo_state::TransactionEdit::Put {
                        value: row.value.to_vec(),
                        expires_at: row.expires_at,
                        no_evict: row.no_evict,
                        access: Default::default(),
                    },
                    None => Change::Delete.into(),
                };
                if engine.is_staged() {
                    changed.push(key.clone());
                }
                edits.push((key, change));
            }
        }
        #[cfg(feature = "search")]
        let edits = nazo_state::native::search::order::swap_changes(read, edits, first, second)?;
        #[cfg(not(feature = "search"))]
        nazo_state::native::catalog::scope(read, &edits)?;
        Ok((edits, changed))
    })?;
    // Ordinary backends notify key watches as part of publication. Staged
    // transactions retain these notifications until the outer atomic commit.
    for key in changed {
        engine.list_pushed(&key);
    }
    Ok(())
}

/// Flush visible rows and the search module's global flush state in one commit.
pub(super) fn flush(
    engine: &(impl Engine + ?Sized),
    selected: Option<DatabaseId>,
) -> io::Result<()> {
    flush_with(engine, selected, || Ok(()))
}

/// Prepare any metadata that must be ready before the flush can commit.
pub(super) fn flush_with<R>(
    engine: &(impl Engine + ?Sized),
    selected: Option<DatabaseId>,
    prepare: impl FnOnce() -> io::Result<R>,
) -> io::Result<R> {
    let _tracking = crate::client::tracking::atomic();
    let _ignore = crate::client::tracking::ignore();
    engine.command_scope(|read| {
        #[cfg(feature = "search")]
        let mut edits = nazo_state::native::search::order::flush_changes(read)?;
        #[cfg(not(feature = "search"))]
        let mut edits = {
            let mut edits = Vec::new();
            read.visit_stored_keys(&mut |key| {
                if nazo_state::native::catalog::search_metadata(key) {
                    edits.push((key.to_vec(), Change::Delete.into()));
                }
                Ok(())
            })?;
            edits
        };
        read.visit_live_types(&mut |physical, _| {
            let visible = match selected {
                Some(id) => id.logical_key(physical).is_some(),
                None => nazo_state::DatabaseId::split(physical).is_some(),
            };
            if visible {
                edits.push((physical.to_vec(), Change::Delete.into()));
            }
            Ok(())
        })?;
        let prepared = prepare()?;
        crate::client::tracking::flushed();
        Ok((edits, prepared))
    })
}
