//! Native snapshot access, with representation updates owned by their capability.
#[cfg(feature = "probabilistic")]
use super::{Change, probabilistic::Sketch};
use super::{Native, NativeBackend};
use std::io;

impl<B: NativeBackend> Native<B> {
    /// Read a snapshot image, first publishing any observable representation
    /// update required by its serializer. Other values retain the read fast path.
    pub fn snapshot_read<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> io::Result<R>,
    ) -> io::Result<R> {
        #[cfg(feature = "probabilistic")]
        {
            let mut read = Some(read);
            let ready = self.0.native_read(key, |value| -> io::Result<Option<R>> {
                if let Some(raw) = value
                    && raw.starts_with(&[super::ESC, b'T'])
                    && let Sketch::Digest(digest) = Sketch::open(raw)?
                    && digest.unmerged_weight != 0
                {
                    return Ok(None);
                }
                read.take().expect("one snapshot")(value).map(Some)
            })??;
            if let Some(result) = ready {
                return Ok(result);
            }
            // A writer may replace or delete the key between the read and this
            // cold path. Recheck the type under the write guard and serialize that
            // value, rather than requiring the digest observed by the first read.
            self.0.native_transaction(&[key], |entries| {
                let entry = entries[0];
                if let Some(entry) = entry
                    && entry.value.starts_with(&[super::ESC, b'T'])
                    && let Sketch::Digest(mut digest) = Sketch::open(entry.value)?
                    && digest.unmerged_weight != 0
                {
                    digest.compress();
                    let value = Sketch::Digest(digest).encode()?;
                    let result = read.take().expect("one snapshot")(Some(&value))?;
                    return Ok((
                        vec![crate::TransactionEdit::Representation {
                            value,
                            expires_at: entry.expires_at,
                        }],
                        result,
                    ));
                }
                let result = read.take().expect("one snapshot")(entry.map(|entry| entry.value))?;
                Ok((vec![Change::Keep.into()], result))
            })
        }
        #[cfg(not(feature = "probabilistic"))]
        {
            // Opaque native values remain readable without their algorithms.
            // The serializer decides whether it can encode the observed type.
            self.0.native_read(key, read)?
        }
    }
}
