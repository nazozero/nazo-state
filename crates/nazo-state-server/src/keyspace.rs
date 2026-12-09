use crate::engine::Engine;
use nazo_state::{Change, DatabaseId};
use std::io;

/// Flush visible rows and the search module's global flush state in one commit.
pub(super) fn flush(
    engine: &(impl Engine + ?Sized),
    selected: Option<DatabaseId>,
) -> io::Result<()> {
    engine.command_scope(|read| {
        let mut edits = nazo_state::native::search::order::flush_changes(read, selected)?;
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
        Ok((edits, ()))
    })
}
