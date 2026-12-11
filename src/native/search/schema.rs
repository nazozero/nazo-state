//! Document admission rules are compiled with the schema and shared by native
//! writes, atomic scopes and recovery. Ordinary indexes carry no expression.
use super::IndexOptions;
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

impl IndexOptions {
    pub fn score(&self) -> f64 {
        f64::from_bits(self.default_score)
    }
    pub(super) fn references(&self, field: &[u8]) -> bool {
        self.language_field.as_deref() == Some(field)
            || self.score_field.as_deref() == Some(field)
            || self.payload_field.as_deref() == Some(field)
            || self
                .filter
                .as_ref()
                .is_some_and(|filter| filter.references(field))
    }
}
