//! Document admission rules are compiled with the schema and shared by native
//! writes, atomic scopes and recovery. Ordinary indexes carry no expression.
use super::expression::{Expr, Value};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{borrow::Cow, io, sync::Arc};

struct Compiled {
    expression: Expr,
    properties: Vec<Vec<u8>>,
}

#[derive(Clone)]
pub struct Filter {
    source: Vec<u8>,
    compiled: Arc<Compiled>,
}
impl PartialEq for Filter {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}
impl Serialize for Filter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.source.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Filter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(Vec::<u8>::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}
impl Filter {
    pub fn new(source: Vec<u8>) -> io::Result<Self> {
        let expression = Expr::parse(&source)?;
        let properties = expression.properties();
        Ok(Self {
            source,
            compiled: Arc::new(Compiled {
                expression,
                properties,
            }),
        })
    }
    pub fn source(&self) -> &[u8] {
        &self.source
    }
    pub(super) fn properties(&self) -> &[Vec<u8>] {
        &self.compiled.properties
    }
    pub fn references(&self, name: &[u8]) -> bool {
        self.compiled
            .properties
            .iter()
            .any(|property| property == name)
    }
    pub fn evaluate<'a>(&'a self, get: &impl Fn(&[u8]) -> Option<Value<'a>>) -> bool {
        // A missing field or failed conversion excludes the document without
        // turning an already valid HSET/JSON.SET into a failed source write.
        self.compiled
            .expression
            .evaluate(get)
            .is_ok_and(|value| value.truth())
    }
}
pub(super) fn json_value(value: &serde_json::Value) -> Value<'_> {
    match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(value) => Value::Number(f64::from(*value)),
        serde_json::Value::Number(value) => Value::Number(value.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::String(value) => Value::Bytes(Cow::Borrowed(value.as_bytes())),
        serde_json::Value::Array(values) => Value::Array(values.iter().map(json_value).collect()),
        serde_json::Value::Object(values) => Value::Map(
            values
                .iter()
                .map(|(key, value)| (key.as_bytes().to_vec(), json_value(value)))
                .collect(),
        ),
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct IndexOptions {
    /// Preserve the configured f64 score exactly, including NaN. Indexed
    /// documents independently retain the reference's f32 score precision.
    pub default_score: u64,
    pub filter: Option<Filter>,
    pub language_field: Option<Vec<u8>>,
    pub score_field: Option<Vec<u8>>,
    pub payload_field: Option<Vec<u8>>,
    pub temporary_seconds: Option<i64>,
    pub no_offsets: bool,
    pub no_fields: bool,
    pub no_frequencies: bool,
    pub no_highlight: bool,
    pub max_text_fields: bool,
    pub skip_initial_scan: bool,
    pub custom_stopwords: bool,
}
impl Default for IndexOptions {
    fn default() -> Self {
        Self {
            default_score: 1f64.to_bits(),
            filter: None,
            language_field: None,
            score_field: None,
            payload_field: None,
            temporary_seconds: None,
            no_offsets: false,
            no_fields: false,
            no_frequencies: false,
            no_highlight: false,
            max_text_fields: false,
            skip_initial_scan: false,
            custom_stopwords: false,
        }
    }
}
impl IndexOptions {
    pub(super) fn admits<'a>(
        &'a self,
        key: &'a [u8],
        get: impl Fn(&[u8]) -> Option<Value<'a>>,
    ) -> bool {
        self.filter.as_ref().is_none_or(|filter| {
            filter.evaluate(&|name| {
                if name == b"__key" {
                    Some(Value::Bytes(Cow::Borrowed(key)))
                } else {
                    get(name)
                }
            })
        })
    }

    pub fn score(&self) -> f64 {
        f64::from_bits(self.default_score)
    }
}
