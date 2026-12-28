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
fn increment(
    backend: &impl NativeBackend,
    key: &[u8],
    delta: i64,
    subtract: bool,
) -> std::io::Result<f64> {
    use nazo_state::{
        ByteEdit, Change,
        native::{WriteIntent, counter_value},
    };
    backend.native_indexed_byte_edit(key, WriteIntent::All, |entry| {
        let n = counter_value(entry.map(|e| e.value), delta, subtract)?;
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

#[path = "../../bindings/commands.rs"]
mod ops;

fn to_js(reply: ops::Reply) -> Result<JsValue, JsError> {
    use ops::Reply::*;
    Ok(match reply {
        Null => JsValue::NULL,
        Bytes(v) => bytes::copy(&v).into(),
        Text(s) => s.into(),
        Bool(b) => b.into(),
        Int(n) if n.unsigned_abs() < 1 << 53 => (n as f64).into(),
        Int(_) => return Err(JsError::new("Integer exceeds JS safe range")),
        List(v) => v
            .into_iter()
            .map(to_js)
            .collect::<Result<Array, _>>()?
            .into(),
    })
}

macro_rules! commands {
    ($store:ty) => {
        #[wasm_bindgen]
        impl $store {
            pub fn command(&self, method: &str, args: Vec<Uint8Array>) -> Result<JsValue, JsError> {
                // A single field needs no temporary argument tables or owned reply.
                match (method, args.as_slice()) {
                    ("hset", [key, field, value]) => {
                        return Ok(self
                            .native()
                            .hset(&key.to_vec(), &field.to_vec(), &value.to_vec())?
                            .into());
                    }
                    ("hget", [key, field]) => {
                        return Ok(self
                            .native()
                            .hread_fields(&key.to_vec(), &[&field.to_vec()], |rows| {
                                rows[0].map(bytes::copy)
                            })?
                            .map_or(JsValue::NULL, Into::into));
                    }
                    _ => {}
                }
                let fields = fields(&args);
                let parts: Vec<_> = fields.iter().map(Vec::as_slice).collect();
                let db = self.native();
                match (method, parts.as_slice()) {
                    ("incr" | "decr", [key, args @ ..]) if args.len() <= 1 => {
                        let delta = args
                            .first()
                            .map(|s| ops::number(s))
                            .transpose()?
                            .unwrap_or(1);
                        Ok(increment(db.backend(), key, delta, method == "decr")?.into())
                    }
                    #[cfg(feature = "search")]
                    _ if method.starts_with("ft.") => to_js(ops::search(
                        &mut self.1.borrow_mut(),
                        self.raw().backend(),
                        method,
                        &parts,
                        |stamps, visit| self.0.index_snapshot(stamps, visit),
                    )?),
                    _ => to_js(ops::invoke(&db, method, &parts)?),
                }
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
