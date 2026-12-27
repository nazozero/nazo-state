//! A browser checkpoint is a versioned sequence of borrowed Postcard rows.
//! Monotonic deadlines are meaningful only within one page or worker.
use super::Store;
use std::io;
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"NZWEB001";

fn clock() -> Result<(Instant, u64), JsError> {
    Ok((
        Instant::now(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_millis()
            .try_into()?,
    ))
}

#[wasm_bindgen]
impl Store {
    pub fn snapshot(&self) -> Result<Vec<u8>, JsError> {
        let (now, wall) = clock()?;
        let mut bytes = MAGIC.to_vec();
        self.0.visit_live_entries(|key, value, deadline| {
            let expires =
                deadline.map(|at| wall + at.saturating_duration_since(now).as_millis() as u64);
            postcard::to_io(&(key, value, expires), &mut bytes).map_err(io::Error::other)?;
            Ok(())
        })?;
        bytes.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&bytes).to_le_bytes());
        Ok(bytes)
    }

    /// Return a fresh instance only after validating the complete image.
    pub fn restore(bytes: &[u8]) -> Result<Store, JsError> {
        let Some((data, checksum)) = bytes.split_last_chunk::<8>() else {
            return Err(JsError::new("Incomplete checkpoint"));
        };
        if xxhash_rust::xxh3::xxh3_64(data) != u64::from_le_bytes(*checksum) {
            return Err(JsError::new("Checkpoint checksum mismatch"));
        }
        let mut rows = data
            .strip_prefix(MAGIC)
            .ok_or_else(|| JsError::new("Unknown checkpoint format"))?;
        let (now, wall) = clock()?;
        let store = Self::open();
        while !rows.is_empty() {
            let ((key, value, expires), rest) =
                postcard::take_from_bytes::<(&[u8], &[u8], Option<u64>)>(rows)?;
            rows = rest;
            let deadline = match expires {
                None => None,
                Some(at) if at <= wall => continue,
                Some(at) => Some(
                    now.checked_add(Duration::from_millis(at - wall))
                        .ok_or_else(|| JsError::new("Invalid checkpoint deadline"))?,
                ),
            };
            store.0.put(key, value, deadline)?;
        }
        Ok(store)
    }
}
