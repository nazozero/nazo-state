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
pub(super) fn matches_id(id: u64, expected: u64) -> bool {
    id >> 10 == expected >> 10
}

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
        self.count(input).map(|value| value as u64)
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
