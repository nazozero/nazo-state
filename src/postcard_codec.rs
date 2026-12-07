use crate::Codec;
use serde::{Serialize, de::DeserializeOwned};
use std::io;

/// Typed access for Serde records using the Postcard wire format. Supply the
/// same record schema in every reader and writer. Encoding allocates the wire
/// buffer; decoding constructs an owned T. Use a custom [`Codec`] for a
/// borrowing or field-selective view.
///
/// `Postcard<T>` is also usable as a key when the record has one deterministic
/// encoding for each logical key. Avoid unordered map iteration, skipped state
/// that participates in identity, and nondeterministic custom serializers in
/// keys. Collection identity is exact encoded bytes.
///
/// ```
/// use nazo_state::{NazoState, Postcard};
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Deserialize, Serialize)]
/// struct User { name: String, visits: u32 }
///
/// let db = NazoState::new();
/// let users = db.collection::<u64, Postcard<User>>("users");
/// users.set_owned(&7, Postcard(User { name: "Ada".into(), visits: 1 }))?;
/// assert_eq!(users.read(&7, |user| user.unwrap().name)?, "Ada");
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Postcard<T>(pub T);

impl<T: Serialize + DeserializeOwned> Codec for Postcard<T> {
    type Encoded<'a>
        = Vec<u8>
    where
        Self: 'a;
    type View<'a> = T;

    fn encode(&self) -> io::Result<Vec<u8>> {
        postcard::to_stdvec(&self.0).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }

    fn decode(bytes: &[u8]) -> io::Result<T> {
        let (value, remaining) = postcard::take_from_bytes(bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if !remaining.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "trailing bytes after Postcard value",
            ));
        }
        Ok(value)
    }
}
