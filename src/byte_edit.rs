//! Prepared, bounded edits to an existing byte value.
use crate::{Change, EntryRef};
use smallvec::SmallVec;
use std::io;

/// One atomic byte edit. Patches preserve the value length and its deadline.
/// Preparation must use the entry passed by the owning store's callback.
#[derive(Debug)]
pub enum ByteEdit {
    Value(Change<Vec<u8>>),
    Patch(BytePatch),
}

impl From<Change<Vec<u8>>> for ByteEdit {
    fn from(change: Change<Vec<u8>>) -> Self {
        Self::Value(change)
    }
}

/// Prepared replacements, held in one owned buffer. One preparation has
/// non-overlapping spans; `append` composes preparations in execution order.
/// Both validation and
/// any allocation happen before the journal accepts the edit. Publication only
/// copies already prepared bytes while the original write guard remains held.
#[derive(Debug)]
pub struct BytePatch {
    value_len: usize,
    spans: SmallVec<[(usize, usize, usize); 3]>,
    bytes: SmallVec<[u8; 48]>,
}

impl BytePatch {
    #[inline]
    pub(crate) fn single(value_len: usize, offset: usize, bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > 48 {
            let mut patch = Self::new(value_len);
            patch.replace(offset, bytes)?;
            return Ok(patch);
        }
        if offset > value_len || bytes.len() > value_len - offset {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            value_len,
            spans: SmallVec::from_slice(&[(offset, 0, bytes.len())]),
            bytes: SmallVec::from_slice(bytes),
        })
    }
    pub fn new(value_len: usize) -> Self {
        Self {
            value_len,
            spans: SmallVec::new(),
            bytes: SmallVec::new(),
        }
    }

    pub fn replace(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.check_span(offset, bytes.len())?;
        self.bytes
            .try_reserve(bytes.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        let first = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        self.spans.push((offset, first, self.bytes.len()));
        Ok(())
    }

    fn check_span(&self, offset: usize, len: usize) -> io::Result<()> {
        let end = offset
            .checked_add(len)
            .filter(|&end| end <= self.value_len)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "byte patch exceeds value")
            })?;
        if self
            .spans
            .iter()
            .any(|&(other, first, last)| offset < other + (last - first) && other < end)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "overlapping byte patches",
            ));
        }
        Ok(())
    }

    /// Split one already-prepared buffer into destination spans. Each pair
    /// gives the destination offset and byte count, in source order.
    pub(crate) fn from_buffer(
        value_len: usize,
        bytes: impl Into<SmallVec<[u8; 48]>>,
        spans: &[(usize, usize)],
    ) -> io::Result<Self> {
        let bytes = bytes.into();
        let mut patch = Self::new(value_len);
        let mut at = 0usize;
        for &(offset, len) in spans {
            if len == 0 {
                continue;
            }
            patch.check_span(offset, len)?;
            let end = at.checked_add(len).ok_or(io::ErrorKind::InvalidInput)?;
            patch.spans.push((offset, at, end));
            at = end;
        }
        if at != bytes.len() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        patch.bytes = bytes;
        Ok(patch)
    }
    pub fn validate(&self, value: &[u8]) -> io::Result<()> {
        if value.len() != self.value_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "byte patch predecessor length changed",
            ));
        }
        Ok(())
    }

    /// Compose a later edit against the same extent. Overlapping spans from
    /// different preparations are applied in order, without rescanning or
    /// copying the predecessor. Return false before changing either image if
    /// retaining this redo would exceed the caller's byte budget.
    pub fn append(&mut self, next: &Self, budget: usize) -> io::Result<bool> {
        if self.value_len != next.value_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "byte patch predecessor length changed",
            ));
        }
        let Some(cost) = self.prepared_bytes().checked_add(next.prepared_bytes()) else {
            return Ok(false);
        };
        if cost > budget {
            return Ok(false);
        }
        self.bytes
            .try_reserve(next.bytes.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        self.spans
            .try_reserve(next.spans.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        let base = self.bytes.len();
        self.bytes.extend_from_slice(&next.bytes);
        self.spans.extend(
            next.spans
                .iter()
                .copied()
                .map(|(offset, first, last)| (offset, base + first, base + last)),
        );
        Ok(true)
    }

    /// Prepared payload and span bookkeeping, excluding spare capacity.
    pub fn prepared_bytes(&self) -> usize {
        self.bytes
            .len()
            .saturating_add(self.spans.len().saturating_mul(std::mem::size_of::<(
                usize,
                usize,
                usize,
            )>()))
    }

    /// True when these replacements leave every byte in a prefix untouched.
    pub fn preserves_prefix(&self, length: usize) -> bool {
        self.spans.iter().all(|&(offset, _, _)| offset >= length)
    }

    pub fn segments(&self) -> impl ExactSizeIterator<Item = (usize, &[u8])> {
        self.spans
            .iter()
            .map(|&(offset, first, last)| (offset, &self.bytes[first..last]))
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
    pub fn changed_bytes(&self) -> usize {
        self.bytes.len()
    }

    pub fn apply(&self, value: &mut [u8]) -> io::Result<()> {
        self.validate(value)?;
        self.apply_validated(value);
        Ok(())
    }

    pub(crate) fn apply_validated(&self, value: &mut [u8]) {
        for (offset, bytes) in self.segments() {
            value[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
    }
}

impl ByteEdit {
    /// Safe fallback for backends that stage private complete values. Ordinary
    /// ByteStore and PersistentStore publication use the patch directly.
    pub fn into_change(self, entry: Option<EntryRef<'_, [u8]>>) -> io::Result<Change<Vec<u8>>> {
        match self {
            Self::Value(change) => Ok(change),
            Self::Patch(patch) => {
                let entry = entry.ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "byte patch requires a live value",
                    )
                })?;
                patch.validate(entry.value)?;
                if patch.is_empty() {
                    return Ok(Change::Keep);
                }
                let mut value = entry.value.to_vec();
                patch.apply_validated(&mut value);
                Ok(Change::Put {
                    value,
                    expires_at: entry.expires_at,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepared_spans_must_cover_the_buffer_and_not_overlap() {
        let bytes = vec![1, 2, 3];
        for spans in [
            [(1, 2), (2, 1)],
            [(0, 1), (3, 2)],
            [(usize::MAX, 1), (0, 2)],
            [(0, 1), (2, 1)],
            [(0, 2), (2, 2)],
        ] {
            assert!(BytePatch::from_buffer(4, bytes.clone(), &spans).is_err());
        }
        let patch = BytePatch::from_buffer(4, bytes, &[(3, 1), (1, 0), (0, 2)]).unwrap();
        let mut value = [0u8; 4];
        patch.apply(&mut value).unwrap();
        assert_eq!(value, [2, 3, 0, 1]);
    }

    #[test]
    fn composed_patches_preserve_order_and_reject_extent_or_budget_changes() {
        let mut first = BytePatch::new(12);
        first.replace(2, b"abcd").unwrap();
        let mut next = BytePatch::new(12);
        next.replace(4, b"XYZ").unwrap();
        assert!(!first.append(&next, first.prepared_bytes()).unwrap());
        let mut value = *b"012345678901";
        first.apply(&mut value).unwrap();
        assert_eq!(&value, b"01abcd678901");
        assert!(first.append(&next, 1024).unwrap());
        first.apply(&mut value).unwrap();
        assert_eq!(&value, b"01abXYZ78901");
        assert!(first.preserves_prefix(2));
        assert!(!first.preserves_prefix(3));
        assert!(first.append(&BytePatch::new(13), 1024).is_err());
        assert!(first.apply(&mut [0; 11]).is_err());
    }
}
