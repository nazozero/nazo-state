//! Stream IDs stay decimal strings. Fields preserve order and duplicate names.
use super::{Store, wal::WalStore};
use js_sys::{Array, Uint8Array};
use nazo_state::native::{
    StreamAutoClaim, StreamDelivery, StreamFieldsRef, StreamThreshold, StreamTrim,
};
use std::io;
use wasm_bindgen::prelude::*;

fn entry(id: &[u8], fields: Option<StreamFieldsRef<'_>>) -> io::Result<JsValue> {
    let values = if let Some(fields) = fields {
        let values = Array::new();
        for pair in fields {
            let (name, value) = pair?;
            values.push(&super::bytes::copy(name));
            values.push(&super::bytes::copy(value));
        }
        values.into()
    } else {
        JsValue::NULL
    };
    Ok(Array::of2(
        &str::from_utf8(id).map_err(io::Error::other)?.into(),
        &values,
    )
    .into())
}

macro_rules! streams {
    ($store:ty) => {
        #[wasm_bindgen]
        impl $store {
            /// Alternating field names and values. Omit id for automatic assignment.
            pub fn xadd(
                &self,
                key: &[u8],
                fields: Vec<Uint8Array>,
                id: Option<String>,
            ) -> Result<String, JsError> {
                if fields.is_empty() || !fields.len().is_multiple_of(2) {
                    return Err(JsError::new("expected field/value pairs"));
                }
                let bytes: Vec<_> = fields.iter().map(Uint8Array::to_vec).collect();
                let pairs: Vec<_> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[field, value]| (field.as_slice(), value.as_slice()))
                    .collect();
                let id =
                    self.native()
                        .xadd(key, id.as_deref().unwrap_or("*").as_bytes(), &pairs)?;
                Ok(String::from_utf8(id)?)
            }

            pub fn xlen(&self, key: &[u8]) -> Result<usize, JsError> {
                Ok(self.native().xlen(key)?)
            }

            #[wasm_bindgen(unchecked_return_type = "[string, Uint8Array[]][]")]
            pub fn xrange(
                &self,
                key: &[u8],
                min: &str,
                max: &str,
                count: Option<usize>,
            ) -> Result<Array, JsError> {
                let rows = Array::new();
                self.native().visit_xrange(
                    key,
                    min.as_bytes(),
                    max.as_bytes(),
                    count,
                    |id, fields| {
                        rows.push(&entry(id, Some(fields))?);
                        Ok(())
                    },
                )?;
                Ok(rows)
            }

            #[wasm_bindgen(unchecked_return_type = "[Uint8Array, [string, Uint8Array[]][]][]")]
            pub fn xread(
                &self,
                keys: Vec<Uint8Array>,
                ids: Vec<String>,
                count: Option<usize>,
            ) -> Result<Array, JsError> {
                let keys: Vec<_> = keys.iter().map(Uint8Array::to_vec).collect();
                let keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
                let ids: Vec<_> = ids.iter().map(String::as_bytes).collect();
                let streams = Array::new();
                self.native()
                    .visit_xread(&keys, &ids, count, |key, records| {
                        let rows = Array::new();
                        for record in records {
                            let (id, fields) = record?;
                            rows.push(&entry(&id, Some(fields))?);
                        }
                        streams.push(&Array::of2(&super::bytes::copy(key), &rows));
                        Ok(())
                    })?;
                Ok(streams)
            }

            pub fn xdel(&self, key: &[u8], ids: Vec<String>) -> Result<usize, JsError> {
                let ids: Vec<_> = ids.iter().map(String::as_bytes).collect();
                Ok(self.native().xdel(key, &ids)?)
            }

            pub fn xtrim(&self, key: &[u8], max_len: usize) -> Result<usize, JsError> {
                let trim = StreamTrim {
                    threshold: StreamThreshold::MaxLen(max_len),
                    approximate_limit: None,
                };
                Ok(self.native().xtrim(key, trim, Default::default())?)
            }

            pub fn xgroup_create(
                &self,
                key: &[u8],
                group: &[u8],
                start: &str,
                mkstream: bool,
            ) -> Result<(), JsError> {
                Ok(self
                    .native()
                    .xgroup_create(key, group, start.as_bytes(), mkstream)?)
            }

            #[wasm_bindgen(unchecked_return_type = "[string, Uint8Array[] | null][]")]
            pub fn xreadgroup(
                &self,
                key: &[u8],
                group: &[u8],
                consumer: &[u8],
                after: &str,
                count: Option<usize>,
                no_ack: Option<bool>,
            ) -> Result<Array, JsError> {
                let rows = Array::new();
                let request = StreamDelivery {
                    group,
                    consumer,
                    after: after.as_bytes(),
                    count: count.unwrap_or(0),
                    no_ack: no_ack.unwrap_or(false),
                };
                self.native().visit_xreadgroup(key, request, |id, fields| {
                    rows.push(&entry(id, fields)?);
                    Ok(())
                })?;
                Ok(rows)
            }

            pub fn xack(
                &self,
                key: &[u8],
                group: &[u8],
                ids: Vec<String>,
            ) -> Result<usize, JsError> {
                let ids: Vec<_> = ids.iter().map(String::as_bytes).collect();
                Ok(self.native().xack(key, group, &ids)?)
            }

            #[wasm_bindgen(unchecked_return_type = "[string, [string, Uint8Array[]][], string[]]")]
            pub fn xautoclaim(
                &self,
                key: &[u8],
                group: &[u8],
                consumer: &[u8],
                min_idle_ms: u32,
                start: &str,
                count: usize,
            ) -> Result<Array, JsError> {
                let request = StreamAutoClaim {
                    group,
                    consumer,
                    min_idle_ms: min_idle_ms.into(),
                    start: start.as_bytes(),
                    count,
                    just_id: false,
                };
                let result = Array::new();
                self.native().visit_xautoclaim(key, request, |page| {
                    let rows = Array::new();
                    for (id, fields) in page.entries {
                        rows.push(&entry(&id, Some(fields))?);
                    }
                    let deleted = Array::new();
                    for id in page.deleted {
                        deleted.push(&str::from_utf8(&id).map_err(io::Error::other)?.into());
                    }
                    result.push(&str::from_utf8(&page.next).map_err(io::Error::other)?.into());
                    result.push(&rows);
                    result.push(&deleted);
                    Ok(())
                })?;
                Ok(result)
            }

            pub fn xpending_count(&self, key: &[u8], group: &[u8]) -> Result<usize, JsError> {
                Ok(self.native().xpending(key, group)?.count)
            }

            pub fn xgroup_destroy(&self, key: &[u8], group: &[u8]) -> Result<bool, JsError> {
                Ok(self.native().xgroup_destroy(key, group)?)
            }
        }
    };
}
streams!(Store);
streams!(WalStore);
