//! Redis module payloads share tagged primitives. Each codec owns its version,
//! value constraints and error label.
use super::length;

const UINT: usize = 2;
#[cfg(any(feature = "probabilistic", feature = "search", feature = "timeseries"))]
const DOUBLE: usize = 4;
#[cfg(any(
    feature = "vector",
    feature = "json",
    feature = "search",
    feature = "timeseries"
))]
const STRING: usize = 5;

pub(super) struct Module(pub(super) &'static str);

impl Module {
    pub(super) fn opcode(&self, input: &mut &[u8], expected: usize) -> Result<(), String> {
        if length(input)? == expected {
            Ok(())
        } else {
            Err(format!("Unexpected {} RDB opcode", self.0))
        }
    }

    pub(super) fn unsigned(&self, input: &mut &[u8]) -> Result<u64, String> {
        self.opcode(input, UINT)?;
        Ok(length(input)? as u64)
    }

    #[cfg(any(feature = "probabilistic", feature = "search", feature = "timeseries"))]
    pub(super) fn double(&self, input: &mut &[u8]) -> Result<f64, String> {
        self.opcode(input, DOUBLE)?;
        Ok(f64::from_le_bytes(
            super::take(input, 8)?.try_into().unwrap(),
        ))
    }

    #[cfg(any(
        feature = "vector",
        feature = "json",
        feature = "search",
        feature = "timeseries"
    ))]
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

#[cfg(any(feature = "vector", feature = "timeseries", feature = "search"))]
pub(super) fn put_bytes(out: &mut Vec<u8>, value: &[u8]) {
    super::len(out, STRING as u64);
    super::string_out(out, value);
}
