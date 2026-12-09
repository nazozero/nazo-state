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

/// Non-overlapping replacements, held in one owned buffer. Both validation and
/// any allocation happen before the journal accepts the edit. Publication only
/// copies already prepared bytes while the original write guard remains held.
#[derive(Debug)]
pub struct BytePatch {
    value_len: usize,
    spans: SmallVec<[(usize, usize, usize); 3]>,
    bytes: Vec<u8>,
}

impl BytePatch {
    pub fn new(value_len: usize) -> Self {
        Self {
            value_len,
            spans: SmallVec::new(),
            bytes: Vec::new(),
        }
    }

    pub fn replace(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let end = offset
            .checked_add(bytes.len())
            .filter(|&end| end <= self.value_len)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "byte patch exceeds value")
            })?;
        if self
            .spans
            .iter()
            .any(|&(other, first, last)| offset < other + last - first && other < end)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "overlapping byte patches",
            ));
        }
        self.bytes
            .try_reserve(bytes.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        let first = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        self.spans.push((offset, first, self.bytes.len()));
        Ok(())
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
