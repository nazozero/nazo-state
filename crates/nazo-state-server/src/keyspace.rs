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
    let changed = engine.command_scope(|read| {
        let mut logical = std::collections::BTreeSet::new();
        read.visit(&mut |physical, _| {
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
            let row_first = read.entry(&first);
            let row_second = read.entry(&second);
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
                if E::STAGED {
                    changed.push(key.clone());
                }
                edits.push((key, change));
            }
        }
        #[cfg(feature = "search")]
        let edits = {
            let now_ms = crate::engine::clock()
                .sample_at(read.command_time())
                .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
                .ok_or_else(|| {
                    io::Error::other("database swap clock outside epoch milliseconds")
                })?;
            let edits = nazo_state::native::search::order::swap_changes(
                read, edits, first, second, now_ms,
            )?;
            edits
        };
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
    let _tracking = crate::client::tracking::atomic();
    let _ignore = crate::client::tracking::ignore();
    engine.command_scope(|read| {
        #[cfg(feature = "search")]
        let mut edits = nazo_state::native::search::order::flush_changes(read, selected)?;
        #[cfg(not(feature = "search"))]
        let mut edits = {
            let mut edits = Vec::new();
            read.visit(&mut |key, _| {
                if nazo_state::native::catalog::search_metadata(key) {
                    edits.push((key.to_vec(), Change::Delete.into()));
                }
                Ok(())
            })?;
            edits
        };
        read.visit(&mut |physical, _| {
            let visible = match selected {
                Some(id) => id.logical_key(physical).is_some(),
                None => physical.first() != Some(&255) || physical.len() >= 9,
            };
            if visible {
                edits.push((physical.to_vec(), Change::Delete.into()));
            }
            Ok(())
        })?;
        crate::client::tracking::flushed();
        Ok((edits, ()))
    })
}
