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

// Each row fixes the native type ID, the RedisJSON CBOR tag and the
// little-endian element representation. Neither ID depends on declaration order.
macro_rules! array_kinds {
    ($($kind:ident = $id:literal, $tag:literal, $repr:ty;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub(super) enum Kind {
            $($kind = $id,)+
        }

        impl Kind {
            fn decode(id: u8) -> io::Result<Self> {
                match id {
                    $($id => Ok(Self::$kind),)+
                    _ => Err(invalid("invalid JSON array type")),
                }
            }
            fn cbor_tag(self) -> u64 {
                match self {
                    $(Self::$kind => $tag,)+
                }
            }
            fn from_cbor(tag: u64) -> io::Result<Self> {
                match tag {
                    $($tag => Ok(Self::$kind),)+
                    _ => Err(invalid("unknown JSON typed array CBOR tag")),
                }
            }
            fn width(self) -> usize {
                match self {
                    $(Self::$kind => size_of::<$repr>(),)+
                }
            }
        }
    };
}

array_kinds! {
    I8   =  1,    72, i8;
    U8   =  2,    64, u8;
    I16  =  3,    77, i16;
    U16  =  4,    69, u16;
    F16  =  5,    84, f16;
    BF16 =  6, 65536, bf16;
    I32  =  7,    78, i32;
    U32  =  8,    70, u32;
    F32  =  9,    85, f32;
    I64  = 10,    79, i64;
    U64  = 11,    71, u64;
    F64  = 12,    86, f64;
}

fn integer(number: &serde_json::Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

impl Kind {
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
    fn signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }
    fn fits_integer(self, n: i128) -> bool {
        let bits = self.width() * 8;
        if self.signed() {
            let limit = 1i128 << (bits - 1);
            (-limit..limit).contains(&n)
        } else {
            (0..(1i128 << bits)).contains(&n)
        }
    }
    pub(super) fn of(value: &Value) -> Option<Self> {
        let number = value.as_number()?;
        if let Some(n) = number.as_i64() {
            // Prefer signed storage at each width, then use its unsigned range.
            return [
                Self::I8,
                Self::U8,
                Self::I16,
                Self::U16,
                Self::I32,
                Self::U32,
                Self::I64,
            ]
            .into_iter()
            .find(|kind| kind.fits_integer(i128::from(n)));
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
        integer(number).is_some_and(|n| self.fits_integer(n))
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
        if self.signed() == other.signed() {
            return Some(if self.width() > other.width() {
                self
            } else {
                other
            });
        }
        // A mixed pair needs all the unsigned bits plus a sign bit. No
        // signed representation can cover the entire U64 range.
        let (signed, unsigned) = if self.signed() {
            (self, other)
        } else {
            (other, self)
        };
        [Self::I16, Self::I32, Self::I64]
            .into_iter()
            .find(|kind| kind.width() >= signed.width() && kind.width() > unsigned.width())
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
    /// Use the same framing when counting a projected subtree and when
    /// writing its physical representation. Precision bytes follow this header.
    pub(super) fn write_header(
        self,
        out: &mut impl io::Write,
        path: &str,
        count: usize,
    ) -> io::Result<usize> {
        let bytes = count
            .checked_mul(self.metadata_width())
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| invalid("JSON array size overflow"))?;
        out.write_all(&(path.len() as u32).to_le_bytes())?;
        out.write_all(path.as_bytes())?;
        out.write_all(&[self as u8])?;
        out.write_all(&bytes.to_le_bytes())?;
        Ok(bytes as usize)
    }

    fn metadata_width(self) -> usize {
        match self {
            Self::F16 | Self::BF16 | Self::F32 => self.width(),
            _ => 0,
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
        let width = self.width();
        out.try_reserve(
            values
                .len()
                .checked_mul(width)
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
            out.extend_from_slice(&word.to_le_bytes()[..width]);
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
const ARRAY_VERSION: [u8; 2] = [0, 1];
pub(super) const ARRAY_FRAMING: usize = ARRAY_VERSION.len() + 2 * size_of::<u32>();
fn extended(raw: &[u8]) -> io::Result<(&[u8], Option<&[u8]>)> {
    if !raw.starts_with(&ARRAY_VERSION) {
        return Ok((raw, None));
    }
    let mut rest = &raw[ARRAY_VERSION.len()..];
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
    fn infer_arrays(value: &Value, path: &str, arrays: &mut BTreeMap<String, Kind>) {
        match value {
            Value::Array(values) => {
                let mut kind = None;
                for (i, value) in values.iter().enumerate() {
                    Self::infer_arrays(value, &child(path, &i.to_string()), arrays);
                    kind = Kind::appended(kind, i, value);
                }
                if let Some(kind) = kind {
                    arrays.insert(path.into(), kind);
                }
            }
            Value::Object(fields) => {
                for (key, value) in fields {
                    Self::infer_arrays(value, &child(path, key), arrays)
                }
            }
            _ => (),
        }
    }
    pub(super) fn from_value(value: Value) -> io::Result<Self> {
        let mut result = Self {
            value,
            arrays: BTreeMap::new(),
        };
        Self::infer_arrays(&result.value, "", &mut result.arrays);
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
        fn has_arrays(value: &Value) -> bool {
            match value {
                Value::Array(_) => true,
                Value::Object(fields) => fields.values().any(has_arrays),
                _ => false,
            }
        }
        let mut out = HEADER.to_vec();
        if !has_arrays(&self.value) {
            super::json_write(&mut out, &self.value)?;
            if out.len() > MAX_JSON_BYTES {
                return Err(invalid("ERR JSON document exceeds limit"));
            }
        } else {
            out.extend_from_slice(&ARRAY_VERSION);
            out.extend_from_slice(&0u32.to_le_bytes());
            let types = self.types();
            super::json_write(
                &mut out,
                &Rendered {
                    value: &self.value,
                    types: &types,
                },
            )?;
            let length = u32::try_from(out.len() - 8).map_err(json_error)?;
            if length as usize + HEADER.len() > MAX_JSON_BYTES {
                return Err(invalid("ERR JSON document exceeds limit"));
            }
            out[4..8].copy_from_slice(&length.to_le_bytes());
            out.extend_from_slice(&(self.arrays.len() as u32).to_le_bytes());
            for (path, kind) in &self.arrays {
                let values = if kind.metadata_width() != 0 {
                    self.value
                        .pointer(path)
                        .and_then(Value::as_array)
                        .ok_or_else(|| invalid("invalid JSON array metadata path"))?
                        .as_slice()
                } else {
                    &[]
                };
                if kind.write_header(&mut out, path, values.len())? != 0 {
                    kind.write_values(values, &mut out)?;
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
    pub(super) fn edit(&mut self, path: &str, edit: &super::JsonEdit) -> io::Result<Option<Value>> {
        use super::JsonEdit;
        let Some(node) = self.value.pointer(path) else {
            return Ok(None);
        };
        if let Some((_, kind, _)) = self.parent_kind(path) {
            if matches!(edit, JsonEdit::Clear) && node.as_f64().is_some_and(|n| n != 0.0) {
                return Err(invalid("ERR bad object type"));
            }
            if let JsonEdit::Add(arg) | JsonEdit::Multiply(arg) | JsonEdit::Power(arg) = edit {
                let old = node.as_number().unwrap();
                let value = if !kind.float()
                    && let Some(b) = integer(arg)
                {
                    let a = integer(old).unwrap();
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
        let result = match edit {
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
                    Self::infer_arrays(
                        value,
                        &child(path, &(index + i).to_string()),
                        &mut self.arrays,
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
                let items = self
                    .value
                    .pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap();
                items.splice(index..index, more.iter().cloned());
                Value::from(items.len())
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
                let output = if matches!(edit, JsonEdit::PopExpanded(_))
                    || matches!(edit, JsonEdit::PopShallow(_))
                        && matches!(value, Value::Null | Value::Bool(_) | Value::Number(_))
                {
                    None
                } else {
                    let types = self.types();
                    Some(Value::String(
                        String::from_utf8(super::to_bytes(&Rendered {
                            value,
                            types: &types,
                        })?)
                        .map_err(json_error)?,
                    ))
                };
                self.shift(path, index, index + 1, 0);
                let removed = self
                    .value
                    .pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                    .remove(index);
                output.unwrap_or(removed)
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
                let items = self
                    .value
                    .pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap();
                items.truncate(end);
                items.drain(..first.min(end));
                Value::from(items.len())
            }
            JsonEdit::Clear => {
                if node.is_array() || node.is_object() {
                    self.arrays.retain(|p, _| p == path || !below(p, path));
                }
                let node = self.value.pointer_mut(path).unwrap();
                let changed = match node {
                    Value::Number(n) if n.as_f64() != Some(0.0) => {
                        *node = Value::from(0);
                        true
                    }
                    Value::Array(a) if !a.is_empty() => {
                        a.clear();
                        true
                    }
                    Value::Object(o) if !o.is_empty() => {
                        o.clear();
                        true
                    }
                    _ => false,
                };
                if !changed {
                    return Ok(None);
                }
                Value::from(1)
            }
            JsonEdit::Toggle => {
                let Value::Bool(b) = self.value.pointer_mut(path).unwrap() else {
                    return Ok(None);
                };
                *b = !*b;
                Value::from(i64::from(*b))
            }
            JsonEdit::AppendString(extra) => {
                let Value::String(s) = self.value.pointer_mut(path).unwrap() else {
                    return Ok(None);
                };
                s.push_str(extra);
                Value::from(s.len())
            }
            JsonEdit::Add(arg) | JsonEdit::Multiply(arg) | JsonEdit::Power(arg) => {
                let node = self.value.pointer_mut(path).unwrap();
                let Value::Number(old) = node else {
                    return Ok(None);
                };
                let multiply = matches!(edit, JsonEdit::Multiply(_));
                let integer = old.as_i64().zip(arg.as_i64()).and_then(|(a, b)| {
                    if matches!(edit, JsonEdit::Power(_)) {
                        u32::try_from(b).ok().and_then(|b| a.checked_pow(b))
                    } else if multiply {
                        a.checked_mul(b)
                    } else {
                        a.checked_add(b)
                    }
                });
                let result = if let Some(n) = integer {
                    n.into()
                } else {
                    let a = old
                        .as_f64()
                        .ok_or_else(|| invalid("ERR result is not a number"))?;
                    let b = arg
                        .as_f64()
                        .ok_or_else(|| invalid("ERR result is not a number"))?;
                    serde_json::Number::from_f64(if matches!(edit, JsonEdit::Power(_)) {
                        a.powf(b)
                    } else if multiply {
                        a * b
                    } else {
                        a + b
                    })
                    .ok_or_else(|| invalid("ERR result is not a number"))?
                };
                *node = Value::Number(result);
                node.clone()
            }
        };
        Ok(Some(result))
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
    pub(super) fn cbor(&self) -> io::Result<Vec<u8>> {
        use ciborium::value::Value as Cbor;
        fn convert(value: &Value, path: &str, arrays: &BTreeMap<String, Kind>) -> io::Result<Cbor> {
            Ok(match value {
                Value::Null => Cbor::Null,
                Value::Bool(value) => Cbor::Bool(*value),
                Value::String(value) => Cbor::Text(value.clone()),
                Value::Number(value) => {
                    if let Some(value) = value.as_i64() {
                        Cbor::Integer(value.into())
                    } else if let Some(value) = value.as_u64() {
                        Cbor::Integer(value.into())
                    } else {
                        Cbor::Float(value.as_f64().unwrap())
                    }
                }
                Value::Array(values) => {
                    if let Some(kind) = arrays.get(path) {
                        let mut bytes = Vec::new();
                        kind.write_values(values, &mut bytes)?;
                        Cbor::Tag(kind.cbor_tag(), Box::new(Cbor::Bytes(bytes)))
                    } else {
                        Cbor::Array(
                            values
                                .iter()
                                .enumerate()
                                .map(|(index, value)| {
                                    convert(value, &child(path, &index.to_string()), arrays)
                                })
                                .collect::<io::Result<_>>()?,
                        )
                    }
                }
                Value::Object(values) => Cbor::Map(
                    values
                        .iter()
                        .map(|(key, value)| {
                            Ok((
                                Cbor::Text(key.clone()),
                                convert(value, &child(path, key), arrays)?,
                            ))
                        })
                        .collect::<io::Result<_>>()?,
                ),
            })
        }
        let value = convert(&self.value, "", &self.arrays)?;
        let mut out = Vec::new();
        ciborium::into_writer(&value, &mut out).map_err(json_error)?;
        Ok(out)
    }
}
