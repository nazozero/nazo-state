//! Metadata stays beside the row and never wraps or copies its value.
use super::{Native, NativeBackend};
use crate::{Change, TransactionEdit};
use std::io;

impl<B: NativeBackend> Native<B> {
    /// Return eviction protection, or None for a missing key.
    pub fn no_evict(&self, key: &[u8]) -> io::Result<Option<bool>> {
        let _peek = crate::AccessNoTouch::enter();
        self.0
            .native_entry(key, |entry| entry.map(|entry| entry.no_evict))
    }

    /// Delete a sampled eviction candidate only if it remains eligible while
    /// holding its mutation guard. Indexed observers share the ordinary DEL path.
    pub fn evict_if_eligible(&self, key: &[u8], volatile: bool) -> io::Result<bool> {
        let _peek = crate::AccessNoTouch::enter();
        self.0.native_indexed_transaction(&[key], |rows| {
            let allowed =
                rows[0].is_some_and(|row| !row.no_evict && (!volatile || row.expires_at.is_some()));
            Ok((
                vec![
                    if allowed {
                        Change::Delete
                    } else {
                        Change::Keep
                    }
                    .into(),
                ],
                allowed,
            ))
        })
    }

    /// Set eviction protection atomically; Some reports whether the bit changed.
    pub fn set_no_evict(&self, key: &[u8], enabled: bool) -> io::Result<Option<bool>> {
        self.0.native_transaction(&[key], |rows| {
            let Some(row) = rows[0] else {
                return Ok((vec![Change::Keep.into()], None));
            };
            let changed = row.no_evict != enabled;
            let edit = if changed {
                TransactionEdit::Metadata {
                    expires_at: row.expires_at,
                    no_evict: enabled,
                }
            } else {
                Change::Keep.into()
            };
            Ok((vec![edit], Some(changed)))
        })
    }
}
