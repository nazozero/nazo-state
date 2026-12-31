//! Index projections and their source rows share the disk commit and snapshot.
use super::{DiskStore, Index};
use crate::{
    Change, TransactionEdit,
    native::{
        NativeBackend,
        search::{IndexDocument, ShardStamp, ShardVisit, order},
    },
};
use std::{
    io,
    time::{Duration, Instant},
};

impl Index {
    pub(super) fn search_cache(&self) -> io::Result<order::Cache> {
        let cache = order::Cache::default();
        if let Some(pos) = self.rows.get(order::CATALOG) {
            cache.publish(Some(&pos.load(&self.file)?));
            for (key, pos) in self.rows.table.iter() {
                if order::document_key(key) {
                    cache.note_metadata(key, Some(&pos.load(&self.file)?));
                }
            }
        }
        Ok(cache)
    }
}

impl DiskStore {
    pub(super) fn publish_search(&self, key: &[u8], edit: &TransactionEdit) {
        let value = match edit {
            TransactionEdit::Value(Change::Put { value, .. })
            | TransactionEdit::Put { value, .. } => Some(value.as_slice()),
            TransactionEdit::Value(Change::Delete) => None,
            _ => return,
        };
        if key == order::CATALOG {
            self.search.publish(value);
        } else {
            self.search.note_metadata(key, value);
        }
    }

    /// Visit one consistent generation without populating the value cache.
    pub fn index_snapshot(
        &self,
        previous: &[ShardStamp],
        visit: &mut ShardVisit<'_>,
    ) -> io::Result<Vec<ShardStamp>> {
        self.read(|index| {
            let epoch = {
                let mut watches = index.watches.lock();
                if watches.registrations.index_epoch() == 0 {
                    watches
                        .registrations
                        .track_index(self.search.shard_epochs(1), 0);
                }
                watches.registrations.index_epoch()
            };
            let now = Instant::now();
            if let [stamp] = previous
                && stamp.epoch == epoch
                && stamp.deadline.is_none_or(|at| at > now)
            {
                return Ok(vec![*stamp]);
            }
            let wall = self.native_time_millis();
            let mut snapshot = order::Snapshot::new(wall, Some(&self.search));
            let mut deadline = None;
            visit(0, None)?;
            for (key, pos) in index.rows.table.iter() {
                if !pos.live(now)
                    || !(order::document_key(key)
                        || matches!(pos.tag, b'h' | b'H' | b'e' | b'E' | b'j')
                            && self.search.matches(key))
                {
                    continue;
                }
                let value = pos.load(&index.file)?;
                let (value, field_deadline) = snapshot.try_value(key, &value, |source| {
                    index
                        .observed(source, now)
                        .map(|pos| pos.load(&index.file))
                        .transpose()
                })?;
                if visit(
                    0,
                    Some(IndexDocument {
                        key,
                        value: &value,
                        deadline: pos.deadline,
                        field_deadline,
                    }),
                )? {
                    let field = field_deadline.and_then(|ms| {
                        now.checked_add(Duration::from_millis(
                            ms.saturating_add(1).saturating_sub(wall),
                        ))
                    });
                    deadline = deadline.into_iter().chain(pos.deadline).chain(field).min();
                }
            }
            Ok(vec![ShardStamp { epoch, deadline }])
        })
    }
}
