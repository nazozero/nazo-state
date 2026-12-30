//! Redis module payloads share tagged primitives. Each codec owns its version,
//! value constraints and error label.
use super::length;

const UINT: usize = 2;
#[cfg(any(
    feature = "probabilistic",
    feature = "search",
    feature = "timeseries",
    feature = "json"
))]
const DOUBLE: usize = 4;
const STRING: usize = 5;

// Redis reserves the low ten bits for each module's encoding version.
pub(super) struct Module(pub(super) &'static str, pub(super) u64);

impl Module {
    pub(super) const fn matches(&self, id: u64) -> bool {
        id >> 10 == self.1 >> 10
    }

    pub(super) const fn version(&self, id: u64) -> Option<u64> {
        if self.matches(id) {
            Some(id & 1023)
        } else {
            None
        }
    }

    #[cfg(feature = "probabilistic")]
    pub(super) fn u32(&self, input: &mut &[u8]) -> Result<u32, String> {
        u32::try_from(self.count(input)?).map_err(|e| e.to_string())
    }

    pub(super) fn opcode(&self, input: &mut &[u8], expected: usize) -> Result<(), String> {
        if length(input)? == expected {
            Ok(())
        } else {
            Err(format!("Unexpected {} RDB opcode", self.0))
        }
    }

    #[cfg(any(
        feature = "probabilistic",
        feature = "search",
        feature = "timeseries",
        feature = "json"
    ))]
    pub(super) fn unsigned(&self, input: &mut &[u8]) -> Result<u64, String> {
        self.opcode(input, UINT)?;
        super::unsigned(input)
    }

    pub(super) fn count(&self, input: &mut &[u8]) -> Result<usize, String> {
        self.opcode(input, UINT)?;
        length(input)
    }

    #[cfg(any(
        feature = "probabilistic",
        feature = "search",
        feature = "timeseries",
        feature = "json"
    ))]
    pub(super) fn double(&self, input: &mut &[u8]) -> Result<f64, String> {
        self.opcode(input, DOUBLE)?;
        Ok(f64::from_le_bytes(
            super::take(input, 8)?.try_into().unwrap(),
        ))
    }

    pub(super) fn bytes(&self, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
        self.opcode(input, STRING)?;
        super::string(input, budget)
    }
}

// Signed values use the same opcode and bit representation.
#[cfg(any(
    feature = "vector",
    feature = "probabilistic",
    feature = "timeseries",
    feature = "search"
))]
pub(super) fn put_unsigned(out: &mut Vec<u8>, value: u64) {
    super::len(out, UINT as u64);
    super::len(out, value);
}

#[cfg(any(feature = "probabilistic", feature = "timeseries", feature = "search"))]
pub(super) fn put_double(out: &mut Vec<u8>, value: f64) {
    super::len(out, DOUBLE as u64);
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn put_bytes(out: &mut Vec<u8>, value: &[u8]) {
    super::len(out, STRING as u64);
    super::string_out(out, value);
}

#[cfg(any(feature = "search", feature = "probabilistic"))]
pub(super) fn put_terminated(out: &mut Vec<u8>, value: &[u8]) -> std::io::Result<()> {
    let size = value
        .len()
        .checked_add(1)
        .ok_or_else(|| std::io::Error::other("RDB string length overflow"))?;
    super::len(out, STRING as u64);
    super::len(out, size as u64);
    out.try_reserve(size).map_err(std::io::Error::other)?;
    out.extend_from_slice(value);
    out.push(0);
    Ok(())
}

#[cfg(feature = "probabilistic")]
pub(super) fn reserve_items<T>(
    count: usize,
    budget: &mut usize,
    label: &'static str,
) -> Result<Vec<T>, String> {
    let overhead = count
        .checked_mul(std::mem::size_of::<T>())
        .ok_or_else(|| format!("{label} size overflow"))?;
    *budget = budget
        .checked_sub(overhead)
        .ok_or_else(|| format!("{label} exceeds decode budget"))?;
    let mut items = Vec::new();
    items.try_reserve_exact(count).map_err(|e| e.to_string())?;
    Ok(items)
}

#[cfg(all(test, feature = "probabilistic"))]
#[path = "../../tests/support/rdb_sketch.rs"]
pub(super) mod sketch;
