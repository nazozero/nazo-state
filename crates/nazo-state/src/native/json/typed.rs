//! Numeric array kinds are observable through JSON paths and arithmetic.
//! Keep their tags beside the compact logical document; ordinary scalar and
//! object documents retain the original representation.
use super::{HEADER, MAX_JSON_BYTES, Value, invalid, json_error};
use half::{bf16, f16};
use serde::{
    Serialize, Serializer,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    ser::{SerializeMap, SerializeSeq},
};
use std::{
    collections::{BTreeMap, HashMap},
    fmt, io,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonFloatHint {
    Fp16,
    Bf16,
    Fp32,
    Fp64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    I8 = 1,
    U8,
    I16,
    U16,
    F16,
    BF16,
    I32,
    U32,
    F32,
    I64,
    U64,
    F64,
}

impl Kind {
    fn decode(id: u8) -> io::Result<Self> {
        Ok(match id {
            1 => Self::I8,
            2 => Self::U8,
            3 => Self::I16,
            4 => Self::U16,
            5 => Self::F16,
            6 => Self::BF16,
            7 => Self::I32,
            8 => Self::U32,
            9 => Self::F32,
            10 => Self::I64,
            11 => Self::U64,
            12 => Self::F64,
            _ => return Err(invalid("invalid JSON array type")),
        })
    }
    fn hint(hint: JsonFloatHint) -> Self {
        match hint {
            JsonFloatHint::Fp16 => Self::F16,
            JsonFloatHint::Bf16 => Self::BF16,
            JsonFloatHint::Fp32 => Self::F32,
            JsonFloatHint::Fp64 => Self::F64,
        }
    }
    fn float(self) -> bool {
        matches!(self, Self::F16 | Self::BF16 | Self::F32 | Self::F64)
    }
    fn narrow(self, value: f64) -> f64 {
        match self {
            Self::F16 => f16::from_f64(value).to_f64(),
            Self::BF16 => bf16::from_f64(value).to_f64(),
            Self::F32 => f64::from(value as f32),
            _ => value,
        }
    }
    fn signed_bits(self) -> Option<u32> {
        match self {
            Self::I8 => Some(8),
            Self::I16 => Some(16),
            Self::I32 => Some(32),
            Self::I64 => Some(64),
            _ => None,
        }
    }
    fn unsigned_bits(self) -> Option<u32> {
        match self {
            Self::U8 => Some(8),
            Self::U16 => Some(16),
            Self::U32 => Some(32),
            Self::U64 => Some(64),
            _ => None,
        }
    }
    fn signed(bits: u32) -> Self {
        match bits {
            8 => Self::I8,
            16 => Self::I16,
            32 => Self::I32,
            _ => Self::I64,
        }
    }
    fn unsigned(bits: u32) -> Self {
        match bits {
            8 => Self::U8,
            16 => Self::U16,
            32 => Self::U32,
            _ => Self::U64,
        }
    }
    pub(super) fn of(value: &Value) -> Option<Self> {
        let number = value.as_number()?;
        if let Some(n) = number.as_i64() {
            for (kind, bits, signed) in [
                (Self::I8, 8, true),
                (Self::U8, 8, false),
                (Self::I16, 16, true),
                (Self::U16, 16, false),
                (Self::I32, 32, true),
                (Self::U32, 32, false),
                (Self::I64, 64, true),
            ] {
                let n = i128::from(n);
                if if signed {
                    n >= -(1i128 << (bits - 1)) && n < (1i128 << (bits - 1))
                } else {
                    n >= 0 && n < (1i128 << bits)
                } {
                    return Some(kind);
                }
            }
        } else if number.is_u64() {
            return Some(Self::U64);
        }
        let n = number.as_f64()?;
        [Self::F16, Self::BF16, Self::F32, Self::F64]
            .into_iter()
            .find(|kind| kind.narrow(n) == n)
    }
    fn fits(self, value: &Value) -> bool {
        let Some(number) = value.as_number() else {
            return false;
        };
        if self.float() {
            return number.is_f64() && number.as_f64().is_some_and(|n| self.narrow(n) == n);
        }
        if let Some(bits) = self.signed_bits() {
            return number.as_i64().is_some_and(|n| {
                let n = i128::from(n);
                n >= -(1i128 << (bits - 1)) && n < (1i128 << (bits - 1))
            });
        }
        let bits = self.unsigned_bits().unwrap();
        number
            .as_u64()
            .is_some_and(|n| u128::from(n) < (1u128 << bits))
    }
    fn promote(self, other: Self) -> Option<Self> {
        if self == other {
            return Some(self);
        }
        if self.float() && other.float() {
            return Some(if self == Self::F64 || other == Self::F64 {
                Self::F64
            } else {
                Self::F32
            });
        }
        if self.float() || other.float() {
            return None;
        }
        if let (Some(a), Some(b)) = (self.signed_bits(), other.signed_bits()) {
            return Some(Self::signed(a.max(b)));
        }
        if let (Some(a), Some(b)) = (self.unsigned_bits(), other.unsigned_bits()) {
            return Some(Self::unsigned(a.max(b)));
        }
        let signed = self.signed_bits().or(other.signed_bits()).unwrap();
        let unsigned = self.unsigned_bits().or(other.unsigned_bits()).unwrap();
        if unsigned == 64 {
            return None;
        }
        Some(Self::signed(signed.max(unsigned * 2)))
    }
    pub(super) fn appended(current: Option<Self>, len: usize, value: &Value) -> Option<Self> {
        if len == 0 {
            return Self::of(value);
        }
        let kind = current?;
        if kind.fits(value) {
            Some(kind)
        } else {
            kind.promote(Self::of(value)?)
        }
    }
    fn cbor_tag(self) -> u64 {
        match self {
            Self::U8 => 64,
            Self::U16 => 69,
            Self::U32 => 70,
            Self::U64 => 71,
            Self::I8 => 72,
            Self::I16 => 77,
            Self::I32 => 78,
            Self::I64 => 79,
            Self::F16 => 84,
            Self::F32 => 85,
            Self::F64 => 86,
            Self::BF16 => 65536,
        }
    }
    fn from_cbor(tag: u64) -> io::Result<Self> {
        Ok(match tag {
            64 => Self::U8,
            69 => Self::U16,
            70 => Self::U32,
            71 => Self::U64,
            72 => Self::I8,
            77 => Self::I16,
            78 => Self::I32,
            79 => Self::I64,
            84 => Self::F16,
            85 => Self::F32,
            86 => Self::F64,
            65536 => Self::BF16,
            _ => return Err(invalid("unknown JSON typed array CBOR tag")),
        })
    }
    fn width(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 | Self::F16 | Self::BF16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            _ => 8,
        }
    }
    fn raw_values(self, bytes: &[u8]) -> io::Result<Vec<Value>> {
        let width = self.width();
        if !bytes.len().is_multiple_of(width) {
            return Err(invalid("invalid JSON typed array length"));
        }
        let mut values = Vec::new();
        values
            .try_reserve_exact(bytes.len() / width)
            .map_err(json_error)?;
        for raw in bytes.chunks_exact(width) {
            let mut word = [0; 8];
            word[..width].copy_from_slice(raw);
            let word = u64::from_le_bytes(word);
            let value = match self {
                Self::I8 => Value::from(word as i8),
                Self::U8 => Value::from(word as u8),
                Self::I16 => Value::from(word as i16),
                Self::U16 => Value::from(word as u16),
                Self::I32 => Value::from(word as i32),
                Self::U32 => Value::from(word as u32),
                Self::I64 => Value::from(word as i64),
                Self::U64 => Value::from(word),
                Self::F16 => Value::from(f16::from_bits(word as u16).to_f64()),
                Self::BF16 => Value::from(bf16::from_bits(word as u16).to_f64()),
                Self::F32 => Value::from(f64::from(f32::from_bits(word as u32))),
                Self::F64 => Value::from(f64::from_bits(word)),
            };
            if !value.is_number() {
                return Err(invalid("non-finite JSON typed array value"));
            }
            values.push(value);
        }
        Ok(values)
    }
    fn write_values(self, values: &[Value], out: &mut Vec<u8>) -> io::Result<()> {
        out.try_reserve(
            values
                .len()
                .checked_mul(self.width())
                .ok_or_else(|| invalid("JSON array size overflow"))?,
        )
        .map_err(json_error)?;
        for value in values {
            let word = match self {
                Self::I8 | Self::I16 | Self::I32 | Self::I64 => value
                    .as_i64()
                    .ok_or_else(|| invalid("invalid JSON integer array"))?
                    as u64,
                Self::U8 | Self::U16 | Self::U32 | Self::U64 => value
                    .as_u64()
                    .ok_or_else(|| invalid("invalid JSON integer array"))?,
                Self::F16 => u64::from(f16::from_f64(value.as_f64().unwrap()).to_bits()),
                Self::BF16 => u64::from(bf16::from_f64(value.as_f64().unwrap()).to_bits()),
                Self::F32 => u64::from((value.as_f64().unwrap() as f32).to_bits()),
                Self::F64 => value.as_f64().unwrap().to_bits(),
            };
            out.extend_from_slice(&word.to_le_bytes()[..self.width()]);
        }
        Ok(())
    }
}

pub(super) fn child(path: &str, field: &str) -> String {
    let mut out = String::with_capacity(path.len() + 1 + field.len());
    out.push_str(path);
    out.push('/');
    for ch in field.chars() {
        match ch {
            '~' => out.push_str("~0"),
            '/' => out.push_str("~1"),
            _ => out.push(ch),
        }
    }
    out
}
fn below(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

#[derive(Clone, Default)]
pub(super) struct Document {
    pub(super) value: Value,
    pub(super) arrays: BTreeMap<String, Kind>,
}

struct Seed<'a> {
    arrays: &'a mut BTreeMap<String, Kind>,
    path: String,
    hint: Option<JsonFloatHint>,
}
impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: de::Error>(self, n: bool) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_i64<E: de::Error>(self, n: i64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_u64<E: de::Error>(self, n: u64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_f64<E: de::Error>(self, n: f64) -> Result<Value, E> {
        Ok(n.into())
    }
    fn visit_str<E: de::Error>(self, s: &str) -> Result<Value, E> {
        Ok(s.into())
    }
    fn visit_string<E: de::Error>(self, s: String) -> Result<Value, E> {
        Ok(s.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        let mut kind = None;
        while let Some(mut value) = seq.next_element_seed(Seed {
            arrays: self.arrays,
            path: child(&self.path, &values.len().to_string()),
            hint: self.hint,
        })? {
            if let Some(hint) = self.hint {
                let desired = Kind::hint(hint);
                if value.is_number() && (values.is_empty() || kind == Some(desired)) {
                    let n = desired.narrow(value.as_f64().unwrap());
                    if !n.is_finite() {
                        return Err(de::Error::custom(format!(
                            "value out of range for {desired:?}"
                        )));
                    }
                    value = Value::from(n);
                    kind = Some(desired);
                } else {
                    kind = Kind::appended(kind, values.len(), &value)
                }
            } else {
                kind = Kind::appended(kind, values.len(), &value)
            }
            values.push(value);
        }
        if let Some(kind) = kind {
            self.arrays.insert(self.path, kind);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let path = child(&self.path, &key);
            if values.contains_key(&key) {
                self.arrays.retain(|p, _| !below(p, &path));
            }
            let value = map.next_value_seed(Seed {
                arrays: self.arrays,
                path,
                hint: self.hint,
            })?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}

fn take<'a>(input: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (part, rest) = input
        .split_at_checked(size)
        .ok_or_else(|| invalid("truncated JSON metadata"))?;
    *input = rest;
    Ok(part)
}
fn size(input: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take(input, 4)?.try_into().unwrap()) as usize)
}
fn extended(raw: &[u8]) -> io::Result<(&[u8], Option<&[u8]>)> {
    if !raw.starts_with(&[0, 1]) {
        return Ok((raw, None));
    }
    let mut rest = &raw[2..];
    let size = size(&mut rest)?;
    let text = take(&mut rest, size)?;
    Ok((text, Some(rest)))
}
pub(super) fn body(raw: &[u8]) -> io::Result<&[u8]> {
    extended(raw).map(|(text, _)| text)
}

impl Document {
    pub(super) fn parse(input: &[u8], hint: Option<JsonFloatHint>) -> io::Result<Self> {
        let mut arrays = BTreeMap::new();
        let mut de = serde_json::Deserializer::from_slice(input);
        let value = Seed {
            arrays: &mut arrays,
            path: String::new(),
            hint,
        }
        .deserialize(&mut de)
        .map_err(json_error)?;
        de.end().map_err(json_error)?;
        Ok(Self { value, arrays })
    }
    pub(super) fn from_value(value: Value) -> io::Result<Self> {
        let mut result = Self {
            value,
            arrays: BTreeMap::new(),
        };
        fn visit(value: &Value, path: &str, arrays: &mut BTreeMap<String, Kind>) {
            match value {
                Value::Array(values) => {
                    let mut kind = None;
                    for (i, value) in values.iter().enumerate() {
                        visit(value, &child(path, &i.to_string()), arrays);
                        kind = Kind::appended(kind, i, value);
                    }
                    if let Some(kind) = kind {
                        arrays.insert(path.into(), kind);
                    }
                }
                Value::Object(fields) => {
                    for (key, value) in fields {
                        visit(value, &child(path, key), arrays)
                    }
                }
                _ => (),
            }
        }
        visit(&result.value, "", &mut result.arrays);
        Ok(result)
    }
    pub(super) fn stored(raw: &[u8]) -> io::Result<Self> {
        let (text, metadata) = extended(raw)?;
        let mut value = super::serialization::read(text)?;
        let Some(mut metadata) = metadata else {
            return Self::from_value(value);
        };
        let count = size(&mut metadata)?;
        if count > metadata.len() / 9 {
            return Err(invalid("invalid JSON array metadata"));
        }
        let mut arrays = BTreeMap::new();
        for _ in 0..count {
            let len = size(&mut metadata)?;
            let path = std::str::from_utf8(take(&mut metadata, len)?).map_err(json_error)?;
            let kind = Kind::decode(take(&mut metadata, 1)?[0])?;
            let bytes = size(&mut metadata)?;
            let data = take(&mut metadata, bytes)?;
            let Some(items) = value.pointer_mut(path).and_then(Value::as_array_mut) else {
                return Err(invalid("invalid JSON array metadata path"));
            };
            if !data.is_empty() {
                let restored = kind.raw_values(data)?;
                if restored.len() != items.len() {
                    return Err(invalid("invalid JSON typed array cardinality"));
                }
                *items = restored;
            }
            if items.iter().any(|item| !kind.fits(item))
                || arrays.insert(path.into(), kind).is_some()
            {
                return Err(invalid("invalid JSON array metadata values"));
            }
        }
        if !metadata.is_empty() {
            return Err(invalid("trailing JSON metadata"));
        }
        Ok(Self { value, arrays })
    }
    pub(super) fn encode(&self) -> io::Result<Vec<u8>> {
        self.encode_scoped(None)
    }

    pub(super) fn encode_scoped(&self, limit: Option<usize>) -> io::Result<Vec<u8>> {
        fn append_json<T: serde::Serialize>(
            out: &mut Vec<u8>,
            value: &T,
            limit: Option<usize>,
        ) -> io::Result<()> {
            if let Some(limit) = limit {
                let mut sink = super::BoundedDocument {
                    bytes: std::mem::take(out),
                    limit,
                };
                super::json_write(&mut sink, value)?;
                *out = sink.bytes;
                Ok(())
            } else {
                super::json_write(out, value)
            }
        }
        fn reserve(out: &[u8], additional: usize, limit: Option<usize>) -> io::Result<()> {
            if limit.is_some_and(|limit| out.len().saturating_add(additional) > limit) {
                Err(crate::resource_limit("value exceeds budget"))
            } else {
                Ok(())
            }
        }
        fn has_arrays(value: &Value) -> bool {
            match value {
                Value::Array(_) => true,
                Value::Object(fields) => fields.values().any(has_arrays),
                _ => false,
            }
        }
        let mut out = HEADER.to_vec();
        if !has_arrays(&self.value) {
            append_json(&mut out, &self.value, limit)?;
            if out.len() > MAX_JSON_BYTES {
                return Err(invalid("ERR JSON document exceeds limit"));
            }
        } else {
            out.extend_from_slice(&[0, 1]);
            out.extend_from_slice(&0u32.to_le_bytes());
            let types = self.types();
            append_json(
                &mut out,
                &Rendered {
                    value: &self.value,
                    types: &types,
                },
                limit,
            )?;
            let length = u32::try_from(out.len() - 8).map_err(json_error)?;
            if length as usize + HEADER.len() > MAX_JSON_BYTES {
                return Err(invalid("ERR JSON document exceeds limit"));
            }
            out[4..8].copy_from_slice(&length.to_le_bytes());
            reserve(&out, 4, limit)?;
            out.extend_from_slice(&(self.arrays.len() as u32).to_le_bytes());
            for (path, kind) in &self.arrays {
                reserve(&out, 9usize.saturating_add(path.len()), limit)?;
                out.extend_from_slice(&(path.len() as u32).to_le_bytes());
                out.extend_from_slice(path.as_bytes());
                out.push(*kind as u8);
                if matches!(kind, Kind::F16 | Kind::BF16 | Kind::F32) {
                    let values = self
                        .value
                        .pointer(path)
                        .and_then(Value::as_array)
                        .ok_or_else(|| invalid("invalid JSON array metadata path"))?;
                    let bytes = values
                        .len()
                        .checked_mul(kind.width())
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| invalid("JSON array size overflow"))?;
                    reserve(&out, 4usize.saturating_add(bytes as usize), limit)?;
                    out.extend_from_slice(&bytes.to_le_bytes());
                    kind.write_values(values, &mut out)?;
                } else {
                    out.extend_from_slice(&0u32.to_le_bytes());
                }
            }
        }
        Ok(out)
    }
    pub(super) fn types(&self) -> HashMap<usize, Kind> {
        self.arrays
            .iter()
            .filter_map(|(path, kind)| {
                self.value
                    .pointer(path)
                    .map(|v| (v as *const Value as usize, *kind))
            })
            .collect()
    }
    pub(super) fn remove_types(&mut self, path: &str) {
        self.arrays.retain(|p, _| !below(p, path));
    }
    pub(super) fn insert_types(&mut self, path: &str, other: &Self) {
        self.remove_types(path);
        for (suffix, kind) in &other.arrays {
            self.arrays.insert(format!("{path}{suffix}"), *kind);
        }
    }
    pub(super) fn parent_kind(&self, path: &str) -> Option<(&str, Kind, usize)> {
        let (parent, field) = path.rsplit_once('/')?;
        let index = field.parse::<usize>().ok()?;
        self.arrays
            .get_key_value(parent)
            .map(|(path, kind)| (path.as_str(), *kind, index))
    }
    pub(super) fn replace_kind(&mut self, path: &str, value: &Value) -> io::Result<()> {
        let Some((parent, kind, _)) = self.parent_kind(path) else {
            return Ok(());
        };
        let len = self
            .value
            .pointer(parent)
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("invalid JSON typed parent"))?
            .len();
        let parent = parent.to_owned();
        match Kind::appended(Some(kind), len.saturating_sub(1), value) {
            Some(kind) => {
                self.arrays.insert(parent, kind);
            }
            None => {
                self.arrays.remove(&parent);
            }
        }
        Ok(())
    }
    pub(super) fn shift(&mut self, parent: &str, start: usize, end: usize, insert: usize) {
        let prefix = format!("{parent}/");
        let old = std::mem::take(&mut self.arrays);
        for (path, kind) in old {
            let Some(tail) = path.strip_prefix(&prefix) else {
                self.arrays.insert(path, kind);
                continue;
            };
            let (index, suffix) = tail
                .find('/')
                .map_or((tail, ""), |at| (&tail[..at], &tail[at..]));
            let Ok(index) = index.parse::<usize>() else {
                self.arrays.insert(path, kind);
                continue;
            };
            if index >= start && index < end {
                continue;
            }
            if index >= end {
                self.arrays.insert(
                    format!("{prefix}{}{suffix}", index - (end - start) + insert),
                    kind,
                );
            } else {
                self.arrays.insert(path, kind);
            }
        }
    }
    pub(super) fn merge(&mut self, path: &str, patch: &Document) -> io::Result<()> {
        if self.parent_kind(path).is_some() {
            return Err(invalid("ERR bad object type"));
        }
        fn apply(
            target: &mut Value,
            path: &str,
            patch: &Value,
            patch_path: &str,
            arrays: &mut BTreeMap<String, Kind>,
            incoming: &BTreeMap<String, Kind>,
        ) {
            let Some(fields) = patch.as_object() else {
                *target = patch.clone();
                arrays.retain(|p, _| !below(p, path));
                if let Some(kind) = incoming.get(patch_path) {
                    arrays.insert(path.into(), *kind);
                }
                let prefix = format!("{patch_path}/");
                for (p, kind) in incoming
                    .range(prefix.clone()..)
                    .take_while(|(p, _)| p.starts_with(&prefix))
                {
                    arrays.insert(format!("{path}{}", &p[patch_path.len()..]), *kind);
                }
                return;
            };
            if !target.is_object() {
                *target = Value::Object(Default::default());
                arrays.retain(|p, _| !below(p, path));
            }
            let target = target.as_object_mut().unwrap();
            for (key, value) in fields {
                let next = child(path, key);
                if value.is_null() {
                    target.shift_remove(key);
                    arrays.retain(|p, _| !below(p, &next));
                } else {
                    apply(
                        target.entry(key).or_insert(Value::Null),
                        &next,
                        value,
                        &child(patch_path, key),
                        arrays,
                        incoming,
                    )
                }
            }
        }
        if let Some(target) = self.value.pointer_mut(path) {
            apply(
                target,
                path,
                &patch.value,
                "",
                &mut self.arrays,
                &patch.arrays,
            )
        }
        Ok(())
    }
    pub(super) fn edit(
        &mut self,
        path: &str,
        edit: &super::JsonEdit,
        remaining_output: Option<&mut usize>,
    ) -> io::Result<Option<Value>> {
        use super::JsonEdit;
        let Some(node) = self.value.pointer(path) else {
            return Ok(None);
        };
        if let Some((_, kind, _)) = self.parent_kind(path) {
            if matches!(edit, JsonEdit::Clear) && node.as_f64().is_some_and(|n| n != 0.0) {
                return Err(invalid("ERR bad object type"));
            }
            if let JsonEdit::Add(arg) | JsonEdit::Multiply(arg) | JsonEdit::Power(arg) = edit {
                let integer = |v: &serde_json::Number| {
                    v.as_i64()
                        .map(i128::from)
                        .or_else(|| v.as_u64().map(i128::from))
                };
                let old = node.as_number().unwrap();
                let value = if !kind.float() && integer(arg).is_some() {
                    let (a, b) = (integer(old).unwrap(), integer(arg).unwrap());
                    let result = match edit {
                        JsonEdit::Add(_) => a.checked_add(b),
                        JsonEdit::Multiply(_) => a.checked_mul(b),
                        _ => u32::try_from(b).ok().and_then(|b| a.checked_pow(b)),
                    }
                    .ok_or_else(|| invalid("ERR numeric overflow"))?;
                    if let Ok(n) = i64::try_from(result) {
                        Value::from(n)
                    } else if let Ok(n) = u64::try_from(result) {
                        Value::from(n)
                    } else {
                        return Err(invalid("ERR numeric overflow"));
                    }
                } else {
                    let (a, b) = (old.as_f64().unwrap(), arg.as_f64().unwrap());
                    let result = match edit {
                        JsonEdit::Add(_) => a + b,
                        JsonEdit::Multiply(_) => a * b,
                        _ => a.powf(b),
                    };
                    if !result.is_finite() {
                        return Err(invalid(if matches!(kind, Kind::F16 | Kind::BF16) {
                            "ERR result is not a number"
                        } else {
                            "ERR numeric overflow"
                        }));
                    }
                    let narrowed = kind.narrow(result);
                    if kind.float() && narrowed.is_finite() {
                        let value = Value::from(narrowed);
                        *self.value.pointer_mut(path).unwrap() = value.clone();
                        return Ok(Some(value));
                    }
                    Value::from(result)
                };
                self.replace_kind(path, &value)?;
                *self.value.pointer_mut(path).unwrap() = value.clone();
                return Ok(Some(value));
            }
        }
        match edit {
            JsonEdit::Append(more) | JsonEdit::Insert(_, more) => {
                let Some(items) = node.as_array() else {
                    return Ok(None);
                };
                let length = items.len();
                let index = if let JsonEdit::Insert(index, _) = edit {
                    let index = super::relative(*index, length);
                    if !(0..=length as i64).contains(&index) {
                        return Err(invalid("ERR index out of bounds"));
                    }
                    index as usize
                } else {
                    length
                };
                let mut kind = self.arrays.get(path).copied();
                for (i, value) in more.iter().enumerate() {
                    kind = Kind::appended(kind, length + i, value);
                }
                self.shift(path, index, index, more.len());
                for (i, value) in more.iter().enumerate() {
                    self.insert_types(
                        &child(path, &(index + i).to_string()),
                        &Self::from_value(value.clone())?,
                    );
                }
                match kind {
                    Some(kind) => {
                        self.arrays.insert(path.into(), kind);
                    }
                    None => {
                        self.arrays.remove(path);
                    }
                }
                edit.apply(self.value.pointer_mut(path).unwrap())
            }
            JsonEdit::Pop(index) | JsonEdit::PopExpanded(index) | JsonEdit::PopShallow(index) => {
                let Some(items) = node.as_array() else {
                    return Ok(None);
                };
                if items.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let index =
                    super::relative(*index, items.len()).clamp(0, items.len() as i64 - 1) as usize;
                let value = &items[index];
                let expanded = matches!(edit, JsonEdit::PopExpanded(_))
                    || matches!(edit, JsonEdit::PopShallow(_))
                        && matches!(value, Value::Null | Value::Bool(_) | Value::Number(_));
                let output = if expanded {
                    // The removed value already belongs to this document;
                    // transfer it, rather than allocate a duplicate subtree.
                    None
                } else {
                    let types = self.types();
                    let rendered = Rendered {
                        value,
                        types: &types,
                    };
                    let bytes = if let Some(remaining) = remaining_output {
                        let bytes = super::json_write_bounded(&rendered, *remaining)?;
                        *remaining -= bytes.len();
                        bytes
                    } else {
                        super::to_bytes(&rendered)?
                    };
                    Some(Value::String(String::from_utf8(bytes).map_err(json_error)?))
                };
                self.shift(path, index, index + 1, 0);
                let removed = self
                    .value
                    .pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                    .remove(index);
                Ok(Some(output.unwrap_or(removed)))
            }
            JsonEdit::Trim(first, last) => {
                let Some(items) = node.as_array() else {
                    return Ok(None);
                };
                let length = items.len();
                let first = super::relative(*first, length).clamp(0, length as i64) as usize;
                let end = super::relative(*last, length)
                    .saturating_add(1)
                    .clamp(0, length as i64) as usize;
                self.shift(path, end, length, 0);
                self.shift(path, 0, first.min(end), 0);
                edit.apply(self.value.pointer_mut(path).unwrap())
            }
            JsonEdit::Clear => {
                if node.is_array() || node.is_object() {
                    self.arrays.retain(|p, _| p == path || !below(p, path));
                }
                edit.apply(self.value.pointer_mut(path).unwrap())
            }
            _ => edit.apply(self.value.pointer_mut(path).unwrap()),
        }
    }
}

pub(super) struct Rendered<'a> {
    pub(super) value: &'a Value,
    pub(super) types: &'a HashMap<usize, Kind>,
}
fn short_half(kind: Kind, value: f64) -> f64 {
    if value.fract() == 0.0 || !value.is_finite() {
        return value;
    }
    let order = value.abs().log10().floor() as i32;
    for digits in 1..=5 {
        let scale = 10f64.powi(digits - 1 - order);
        let rounded = (value * scale).round() / scale;
        if kind.narrow(rounded) == value {
            return rounded;
        }
    }
    value
}
impl Serialize for Rendered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.value {
            Value::Array(values) => {
                let mut seq = serializer.serialize_seq(Some(values.len()))?;
                let kind = self
                    .types
                    .get(&(self.value as *const Value as usize))
                    .copied();
                for value in values {
                    match kind {
                        Some(Kind::F32) => {
                            seq.serialize_element(&(value.as_f64().unwrap() as f32))?
                        }
                        Some(kind @ (Kind::F16 | Kind::BF16)) => {
                            seq.serialize_element(&short_half(kind, value.as_f64().unwrap()))?
                        }
                        _ => seq.serialize_element(&Rendered {
                            value,
                            types: self.types,
                        })?,
                    }
                }
                seq.end()
            }
            Value::Object(fields) => {
                let mut map = serializer.serialize_map(Some(fields.len()))?;
                for (key, value) in fields {
                    map.serialize_entry(
                        key,
                        &Rendered {
                            value,
                            types: self.types,
                        },
                    )?;
                }
                map.end()
            }
            _ => self.value.serialize(serializer),
        }
    }
}

impl Document {
    pub(super) fn from_cbor(input: &[u8]) -> io::Result<Self> {
        use ciborium::value::Value as Cbor;
        fn convert(
            value: Cbor,
            path: &str,
            arrays: &mut BTreeMap<String, Kind>,
            depth: usize,
        ) -> io::Result<Value> {
            if depth > 128 {
                return Err(invalid("JSON nesting depth limit exceeded"));
            }
            Ok(match value {
                Cbor::Null => Value::Null,
                Cbor::Bool(value) => value.into(),
                Cbor::Text(value) => value.into(),
                Cbor::Integer(value) => {
                    if let Ok(value) = i64::try_from(value) {
                        value.into()
                    } else {
                        u64::try_from(value).map(Value::from).map_err(json_error)?
                    }
                }
                Cbor::Float(value) => Value::from(value),
                Cbor::Array(values) => {
                    let mut kind = None;
                    let mut result = Vec::new();
                    result.try_reserve(values.len()).map_err(json_error)?;
                    for (index, value) in values.into_iter().enumerate() {
                        let value =
                            convert(value, &child(path, &index.to_string()), arrays, depth + 1)?;
                        kind = Kind::appended(kind, index, &value);
                        result.push(value);
                    }
                    if let Some(kind) = kind {
                        arrays.insert(path.into(), kind);
                    }
                    Value::Array(result)
                }
                Cbor::Map(values) => {
                    let mut result = serde_json::Map::new();
                    for (key, value) in values {
                        let Cbor::Text(key) = key else {
                            return Err(invalid("invalid JSON CBOR object key"));
                        };
                        let next = child(path, &key);
                        if result.contains_key(&key) {
                            arrays.retain(|p, _| !below(p, &next));
                        }
                        let value = convert(value, &next, arrays, depth + 1)?;
                        result.insert(key, value);
                    }
                    Value::Object(result)
                }
                Cbor::Tag(tag, inner) => {
                    let Cbor::Bytes(bytes) = *inner else {
                        return Err(invalid("invalid JSON typed array"));
                    };
                    let kind = Kind::from_cbor(tag)?;
                    let values = kind.raw_values(&bytes)?;
                    arrays.insert(path.into(), kind);
                    Value::Array(values)
                }
                _ => return Err(invalid("invalid JSON CBOR value")),
            })
        }
        let cbor =
            ciborium::de::from_reader_with_recursion_limit(input, 128).map_err(json_error)?;
        let mut arrays = BTreeMap::new();
        let value = convert(cbor, "", &mut arrays, 0)?;
        Ok(Self { value, arrays })
    }
    pub(super) fn cbor(&self, limit: Option<usize>) -> io::Result<Vec<u8>> {
        let types = self.types();
        let remaining = limit.map(std::cell::Cell::new);
        let value = CborView {
            value: &self.value,
            types: &types,
            remaining: remaining.as_ref(),
        };
        let mut out = Vec::new();
        if let Some(remaining) = &remaining {
            struct Output<'a> {
                bytes: &'a mut Vec<u8>,
                remaining: &'a std::cell::Cell<usize>,
            }
            impl io::Write for Output<'_> {
                fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                    let remaining = self
                        .remaining
                        .get()
                        .checked_sub(bytes.len())
                        .ok_or_else(|| invalid("ERR JSON CBOR output exceeds limit"))?;
                    self.bytes.extend_from_slice(bytes);
                    self.remaining.set(remaining);
                    Ok(bytes.len())
                }
                fn flush(&mut self) -> io::Result<()> {
                    Ok(())
                }
            }
            ciborium::into_writer(
                &value,
                Output {
                    bytes: &mut out,
                    remaining,
                },
            )
            .map_err(json_error)?;
        } else {
            ciborium::into_writer(&value, &mut out).map_err(json_error)?;
        }
        Ok(out)
    }
}

/// Serialize the existing logical document, rather than construct a second CBOR tree.
struct CborView<'a> {
    value: &'a Value,
    types: &'a HashMap<usize, Kind>,
    remaining: Option<&'a std::cell::Cell<usize>>,
}
impl Serialize for CborView<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let view = |value| CborView {
            value,
            types: self.types,
            remaining: self.remaining,
        };
        match self.value {
            Value::Array(values) => {
                if let Some(kind) = self
                    .types
                    .get(&(self.value as *const Value as usize))
                    .copied()
                {
                    // The packed typed payload has a known size before allocation.
                    if self.remaining.is_some_and(|remaining| {
                        values.len().saturating_mul(kind.width()) > remaining.get()
                    }) {
                        return Err(serde::ser::Error::custom(
                            "ERR JSON CBOR output exceeds limit",
                        ));
                    }
                    let mut bytes = Vec::new();
                    kind.write_values(values, &mut bytes)
                        .map_err(serde::ser::Error::custom)?;
                    struct Bytes<'a>(&'a [u8]);
                    impl Serialize for Bytes<'_> {
                        fn serialize<S: Serializer>(
                            &self,
                            serializer: S,
                        ) -> Result<S::Ok, S::Error> {
                            serializer.serialize_bytes(self.0)
                        }
                    }
                    ciborium::tag::Captured(Some(kind.cbor_tag()), Bytes(&bytes))
                        .serialize(serializer)
                } else {
                    let mut seq = serializer.serialize_seq(Some(values.len()))?;
                    for value in values {
                        seq.serialize_element(&view(value))?;
                    }
                    seq.end()
                }
            }
            Value::Object(fields) => {
                let mut map = serializer.serialize_map(Some(fields.len()))?;
                for (key, value) in fields {
                    map.serialize_entry(key, &view(value))?;
                }
                map.end()
            }
            _ => self.value.serialize(serializer),
        }
    }
}
