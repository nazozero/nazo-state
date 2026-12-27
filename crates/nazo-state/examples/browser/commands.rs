//! Byte-key operations shared by the in-memory and OPFS bindings.
use super::{Store, bytes, wal::WalStore};
use js_sys::{Array, Uint8Array};
use nazo_state::native::{NativeBackend, decode_string};
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

fn fields(args: &[Uint8Array]) -> Vec<Vec<u8>> {
    args.iter().map(Uint8Array::to_vec).collect()
}

#[path = "../../bindings/transaction.rs"]
mod transaction;

fn snapshot(value: Option<Uint8Array>, ttl: Option<Duration>) -> Array {
    let ms = ttl.map(|remaining| (remaining.as_secs_f64() * 1_000.0).ceil());
    Array::of2(&value.into(), &ms.into())
}

// A Dart JS integer must remain exact. Reject overflow before publication
// so retrying an error cannot increment the counter twice.
fn increment(backend: &impl NativeBackend, key: &[u8], delta: i64) -> std::io::Result<f64> {
    use nazo_state::{
        ByteEdit, Change,
        native::{WriteIntent, counter_value},
    };
    backend.native_indexed_byte_edit(key, WriteIntent::All, |entry| {
        let n = counter_value(entry.map(|e| e.value), delta, false)?;
        if n.unsigned_abs() >= 1 << 53 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Counter exceeds the exact JS integer range",
            ));
        }
        let change = Change::Put {
            value: n.to_string().into_bytes(),
            expires_at: entry.and_then(|e| e.expires_at),
        };
        Ok((ByteEdit::Value(change), n as f64))
    })
}

macro_rules! commands {
    ($store:ty) => {
        #[wasm_bindgen]
        impl $store {
            pub fn command(&self, method: &str, args: Vec<Uint8Array>) -> Result<JsValue, JsError> {
                #[cfg(feature = "search")]
                use nazo_state::native::{DocumentPath, JsonSetMode};
                let fields = fields(&args);
                let parts: Vec<_> = fields.iter().map(Vec::as_slice).collect();
                let db = self.native();
                Ok(match (method, parts.as_slice()) {
                    ("hset", [key, field, value]) => db.hset(key, field, value)?.into(),
                    ("hset", [key, pairs @ ..])
                        if !pairs.is_empty() && pairs.len().is_multiple_of(2) =>
                    {
                        let fields: Vec<_> = pairs
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|&[k, v]| (k, v))
                            .collect();
                        db.hset_multiple(key, &fields)?.into()
                    }
                    ("hget", [key, field]) => db
                        .hread_fields(key, &[field], |values| values[0].map(bytes::copy))?
                        .into(),
                    #[cfg(feature = "search")]
                    ("json.set", [key, path, value]) => db
                        .json_set(key, &DocumentPath::parse(path)?, value, JsonSetMode::Set)?
                        .into(),
                    #[cfg(feature = "search")]
                    ("json.get", [key, paths @ ..]) => db
                        .json_get_paths_raw(key, paths)?
                        .as_deref()
                        .map(bytes::copy)
                        .into(),
                    ("incr", [key, args @ ..]) if args.len() <= 1 => {
                        let delta = match args {
                            [delta] => str::from_utf8(delta)?.parse()?,
                            _ => 1,
                        };
                        increment(db.backend(), key, delta)?.into()
                    }
                    #[cfg(feature = "search")]
                    _ if method.starts_with("ft.") => return self.search(method, &parts),
                    _ => return Err(JsError::new("Invalid operation or arguments")),
                })
            }

            pub fn commit(&self, args: Vec<Uint8Array>) -> Result<bool, JsError> {
                let fields = fields(&args);
                let parts: Vec<_> = fields.iter().map(Vec::as_slice).collect();
                Ok(transaction::commit(self.native().backend(), &parts)?)
            }

            pub fn mget(&self, keys: Vec<Uint8Array>) -> Result<Array, JsError> {
                let keys = fields(&keys);
                let refs: Vec<_> = keys.iter().map(Vec::as_slice).collect();
                Ok(self.native().mread(&refs, |rows| {
                    rows.iter()
                        .map(|row| JsValue::from(row.map(bytes::copy)))
                        .collect()
                })?)
            }

            pub fn mset(&self, args: Vec<Uint8Array>) -> Result<(), JsError> {
                let fields = fields(&args);
                let (pairs, rest) = fields.as_chunks::<2>();
                if pairs.is_empty() || !rest.is_empty() {
                    return Err(JsError::new("Expected one or more key/value pairs"));
                }
                let pairs: Vec<_> = pairs
                    .iter()
                    .map(|[k, v]| (k.as_slice(), v.as_slice()))
                    .collect();
                Ok(self.native().mset(&pairs)?)
            }

            // Capture bytes and the remaining deadline under the same read guard.
            pub fn snapshot(&self, key: &[u8], keys_only: bool) -> Result<Array, JsError> {
                let db = self.native();
                if keys_only {
                    return Ok(snapshot(None, db.backend().native_ttl(key)?.flatten()));
                }
                db.backend().native_entry(key, |row| {
                    let Some(entry) = row else {
                        return Ok(Array::new());
                    };
                    let ttl = entry
                        .expires_at
                        .map(|at| at.saturating_duration_since(Instant::now()));
                    Ok(snapshot(
                        Some(bytes::copy(decode_string(entry.value)?)),
                        ttl,
                    ))
                })?
            }
        }
    };
}
commands!(Store);
commands!(WalStore);
