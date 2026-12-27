//! The index catalog and postings use physical keys, outside the document keyspace.
use super::{Store, bytes, wal::WalStore};
use js_sys::Array;
use nazo_state::native::{format_float, search::Indexes};
use wasm_bindgen::prelude::*;

fn page(raw: &[u8]) -> Result<usize, JsError> {
    Ok(str::from_utf8(raw)?.parse()?)
}

macro_rules! search {
    ($store:ty) => {
        impl $store {
            pub(super) fn search(&self, method: &str, args: &[&[u8]]) -> Result<JsValue, JsError> {
                let raw = self.raw();
                let db = raw.backend();
                let mut indexes = self.1.borrow_mut();
                match (method, args) {
                    ("ft.create", [name, source, prefix, fields @ ..]) => {
                        indexes.create(db, name, source, prefix, fields)?;
                        Ok(JsValue::NULL)
                    }
                    ("ft.drop", [name]) => {
                        indexes.drop_index(db, name)?;
                        Ok(JsValue::NULL)
                    }
                    ("ft.list", []) => {
                        let rows = Array::new();
                        for name in Indexes::list(db)? {
                            rows.push(&bytes::copy(&name));
                        }
                        Ok(rows.into())
                    }
                    ("ft.search", [name, query, args @ ..]) => {
                        let (offset, limit) = match args {
                            [] => (0, 10),
                            [offset, limit] => (page(offset)?, page(limit)?),
                            _ => return Err(JsError::new("expected offset and limit")),
                        };
                        let (total, hits) =
                            indexes.search(db, name, query, offset, limit, |stamps, visit| {
                                self.0.index_snapshot(stamps, visit)
                            })?;
                        let rows = Array::of1(&JsValue::from_f64(total as f64));
                        for hit in hits {
                            rows.push(&Array::of2(
                                &bytes::copy(hit.name),
                                &format_float(hit.score).as_str().into(),
                            ));
                        }
                        Ok(rows.into())
                    }
                    _ => Err(JsError::new("invalid search operation or arguments")),
                }
            }
        }
    };
}
search!(Store);
search!(WalStore);
