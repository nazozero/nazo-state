use super::{Cluster, Engine, io, owns, slot};
#[cfg(feature = "search")]
use nazo_state::native::NativeBackend;
use nazo_state::{Change, DatabaseId};

impl Cluster {
    pub(crate) fn trim(&self, db: &impl Engine, ranges: &[(u16, u16)]) -> io::Result<()> {
        let mut selected = [false; 16384];
        for &(first, last) in ranges {
            selected[usize::from(first)..=usize::from(last)].fill(true);
        }
        #[cfg(feature = "search")]
        let now = crate::commands::Adapter::new(db).native_time_millis();
        db.command_scope(|read| {
            // EXEC already owns the storage scope. Take cluster control second in
            // both paths, avoiding an inverse order with a standalone TRIMSLOTS.
            let source = self.state_source();
            let state = source.lock().unwrap();
            if !crate::replay::replaying() && state.own.master.is_none() {
                for &(first, last) in ranges {
                    for slot in first..=last {
                        if owns(&state.own, slot) || state.importing.contains_key(&slot) {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidInput,
                                format!("ERR the slot {slot} is served by this node"),
                            ));
                        }
                    }
                }
            }
            let mut removed = Vec::new();
            read.visit_stored_keys(&mut |physical| {
                if let Some(key) = DatabaseId(0).logical_key(physical) {
                    let slot = slot(key);
                    if selected[usize::from(slot)] && read.entry(physical).is_some() {
                        removed.push(physical.to_vec());
                    }
                }
                Ok(())
            })?;
            #[cfg(feature = "search")]
            let keys = removed.iter().map(Vec::as_slice).collect::<Vec<_>>();
            let changes: Vec<_> = removed
                .iter()
                .map(|key| (key.clone(), Change::Delete.into()))
                .collect();
            #[cfg(feature = "search")]
            let changes = nazo_state::native::search::order::scope_changes(
                read,
                changes,
                now,
                &keys,
                db.search_indexing_options(),
            )?;
            #[cfg(not(feature = "search"))]
            nazo_state::native::catalog::scope(read, &changes)?;
            Ok((changes, ()))
        })
    }
}
