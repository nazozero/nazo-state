//! JSON documents use a separate value tag in the ordinary keyspace.
//! Keep the compact document directly readable at the root. Parse only for path operations.
use super::{Change, ESC, Native, NativeBackend, invalid};
use serde_json::Value;
use serde_json_path::JsonPath;
use std::{borrow::Cow, io};

const HEADER: [u8; 2] = [ESC, b'j'];

fn json_error(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error.to_string())
}

pub(super) fn body(raw: &[u8]) -> io::Result<&[u8]> {
    raw.strip_prefix(&HEADER)
        .ok_or_else(|| json_error("Existing key has wrong Redis type"))
}

fn decode(raw: &[u8]) -> io::Result<Value> {
    serde_json::from_slice(raw).map_err(json_error)
}

fn encode(doc: &Value) -> io::Result<Vec<u8>> {
    let mut bytes = HEADER.to_vec();
    serde_json::to_writer(&mut bytes, doc).map_err(json_error)?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err(invalid("ERR JSON document exceeds limit"));
    }
    Ok(bytes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JsonSetMode {
    Set,
    Nx,
    Xx,
}

/// Consecutive path steps run against the document in order. Applying each step to the
/// current frontier bounds duplicate matches across unions and recursive descents.
pub struct DocumentPath {
    source: String,
    modern: bool,
    steps: Vec<JsonPath>,
    root_queries: Option<Vec<JsonPath>>,
    leaf: Option<String>,
    index: Option<i64>,
    static_path: bool,
}

impl DocumentPath {
    pub fn parse(raw: &[u8]) -> io::Result<Self> {
        let source = std::str::from_utf8(raw).map_err(|_| invalid("ERR invalid JSON path"))?;
        let modern = source.starts_with('$');
        let path = if modern {
            Cow::Borrowed(source)
        } else if source == "." {
            Cow::Borrowed("$")
        } else if source.starts_with(['.', '[']) {
            Cow::Owned(format!("${source}"))
        } else {
            Cow::Owned(format!("$.{source}"))
        };
        if path.len() > 4096 {
            return Err(invalid("ERR JSON path is too long"));
        }
        let bytes = path.as_bytes();
        let mut pos = 1;
        let mut steps = Vec::new();
        let mut leaf = None;
        let mut index = None;
        let mut static_path = true;
        let mut root_queries = path[1..].contains('$').then(Vec::new);
        while pos < bytes.len() {
            let start = pos;
            if bytes[pos] == b'.' {
                pos += 1;
                if bytes.get(pos) == Some(&b'.') {
                    pos += 1;
                }
                if bytes.get(pos) != Some(&b'[') {
                    while pos < bytes.len() && !matches!(bytes[pos], b'.' | b'[') {
                        pos += 1;
                    }
                }
            }
            // Only consume a bracket here if this step starts with it (or with ..[).
            if bytes.get(pos) == Some(&b'[') && (pos == start || &bytes[start..pos] == b"..") {
                let mut depth = 0usize;
                let mut quote = None;
                while pos < bytes.len() {
                    let byte = bytes[pos];
                    pos += 1;
                    if let Some(q) = quote {
                        if byte == b'\\' {
                            pos = (pos + 1).min(bytes.len());
                        } else if byte == q {
                            quote = None;
                        }
                    } else {
                        match byte {
                            b'\'' | b'"' => quote = Some(byte),
                            b'[' | b'(' => {
                                depth += 1;
                                if depth > 32 {
                                    return Err(invalid("ERR JSON path nesting limit"));
                                }
                            }
                            b')' | b']' => {
                                depth = depth
                                    .checked_sub(1)
                                    .ok_or_else(|| invalid("ERR invalid JSON path"))?;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                if depth != 0 || quote.is_some() {
                    return Err(invalid("ERR incomplete JSON path"));
                }
            }
            if start == pos || steps.len() >= 128 {
                return Err(invalid("ERR invalid or oversized JSON path"));
            }
            if let Some(queries) = &mut root_queries {
                queries.push(
                    JsonPath::parse(&path[..pos]).map_err(|_| invalid("ERR invalid JSON path"))?,
                );
            }
            let step = &path[start..pos];
            // Only a singular object member can be created when a path does not exist.
            leaf = step
                .strip_prefix('.')
                .filter(|s| !s.is_empty() && !s.starts_with('.') && *s != "*")
                .map(str::to_owned);
            if let Some(quoted) = step.strip_prefix("[\"").and_then(|s| s.strip_suffix("\"]")) {
                leaf = serde_json::from_str(&format!("\"{quoted}\"")).ok();
            } else if let Some(name) = step.strip_prefix("['").and_then(|s| s.strip_suffix("']"))
                && !name.contains(['\'', '\\'])
            {
                leaf = Some(name.to_owned());
            }
            index = step
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse().ok());
            static_path &= leaf.is_some() || index.is_some();
            steps.push(JsonPath::parse(&format!("${step}")).map_err(json_error)?);
        }
        Ok(Self {
            source: source.to_owned(),
            modern,
            steps,
            root_queries,
            leaf,
            index,
            static_path,
        })
    }
    pub fn modern(&self) -> bool {
        self.modern
    }
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn matches<'a>(&self, doc: &'a Value) -> io::Result<Vec<&'a Value>> {
        Ok(self
            .select(doc, self.steps.len())?
            .into_iter()
            .map(|(_, v)| v)
            .collect())
    }

    fn select<'a>(&self, doc: &'a Value, steps: usize) -> io::Result<Vec<(String, &'a Value)>> {
        if steps > 0
            && let Some(queries) = &self.root_queries
        {
            let result = queries[steps - 1].query_located(doc);
            if result.len() > 1_000_000 {
                return Err(invalid("ERR JSON path result exceeds budget"));
            }
            let mut bytes = 0usize;
            let mut values = Vec::with_capacity(result.len());
            for item in result.iter() {
                let path = item.location().to_json_pointer();
                bytes = bytes.saturating_add(path.len());
                if bytes > MAX_JSON_BYTES {
                    return Err(invalid("ERR JSON path result exceeds budget"));
                }
                values.push((path, item.node()));
            }
            return Ok(values);
        }
        let mut values = vec![(String::new(), doc)];
        let mut work: usize = 0;
        let mut path_bytes: usize = 0;
        for step in &self.steps[..steps] {
            let mut next = Vec::new();
            for (prefix, value) in values {
                let matches = step.query_located(value);
                work = work.saturating_add(1 + matches.len());
                if work > 1_000_000 {
                    return Err(invalid("ERR JSON path result exceeds budget"));
                }
                for item in matches.iter() {
                    let suffix = item.location().to_json_pointer();
                    path_bytes = path_bytes
                        .saturating_add(prefix.len())
                        .saturating_add(suffix.len());
                    if path_bytes > MAX_JSON_BYTES {
                        return Err(invalid("ERR JSON path result exceeds budget"));
                    }
                    next.push((format!("{prefix}{suffix}"), item.node()));
                }
            }
            values = next;
        }
        Ok(values)
    }
}

impl<B: NativeBackend> Native<B> {
    /// Borrow the compact JSON document without reparsing the root.
    pub fn json_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0
            .native_read(key, |raw| Ok(f(raw.map(body).transpose()?)))?
    }

    pub fn json_query<R>(
        &self,
        key: &[u8],
        path: &DocumentPath,
        f: impl FnOnce(Option<&[&Value]>) -> R,
    ) -> io::Result<R> {
        self.json_read(key, |raw| -> io::Result<R> {
            let Some(raw) = raw else {
                return Ok(f(None));
            };
            let doc = decode(raw)?;
            let nodes = path.select(&doc, path.steps.len())?;
            Ok(f(Some(
                &nodes.iter().map(|(_, value)| *value).collect::<Vec<_>>(),
            )))
        })?
    }

    pub fn json_set(
        &self,
        key: &[u8],
        path: &DocumentPath,
        json: &[u8],
        mode: JsonSetMode,
    ) -> io::Result<bool> {
        self.set_or_merge(key, path, json, mode, false)
    }

    /// Apply RFC 7396 to existing values selected by the path.
    pub fn json_merge(&self, key: &[u8], path: &DocumentPath, patch: &[u8]) -> io::Result<bool> {
        self.set_or_merge(key, path, patch, JsonSetMode::Set, true)
    }

    fn set_or_merge(
        &self,
        key: &[u8],
        path: &DocumentPath,
        raw_json: &[u8],
        mode: JsonSetMode,
        merge: bool,
    ) -> io::Result<bool> {
        self.edit(key, |raw| {
            let bytes = raw.map(body).transpose()?;
            let value = decode(raw_json)?;
            if path.steps.is_empty() && !merge {
                if (bytes.is_some() && mode == JsonSetMode::Nx)
                    || (bytes.is_none() && mode == JsonSetMode::Xx)
                {
                    return Ok((Change::Keep, false));
                }
                return Ok((Change::set(encode(&value)?), true));
            }
            let mut doc = bytes.map(decode).transpose()?;
            let plan = SetPlan::prepare(doc.as_ref(), path, mode)?;
            if plan.apply(&mut doc, &value, raw_json.len(), merge)? {
                Ok((
                    Change::set(encode(doc.as_ref().expect("updated document"))?),
                    true,
                ))
            } else {
                Ok((Change::Keep, false))
            }
        })
    }

    pub fn json_del(&self, key: &[u8], path: &DocumentPath) -> io::Result<usize> {
        self.edit(key, |raw| {
            let Some(raw) = raw.map(body).transpose()? else {
                return Ok((Change::Keep, 0));
            };
            if path.steps.is_empty() {
                return Ok((Change::Delete, 1));
            }
            let mut doc = decode(raw)?;
            let mut targets: Vec<_> = path
                .select(&doc, path.steps.len())?
                .into_iter()
                .map(|(ptr, _)| ptr)
                .collect();
            // Remove descendants before ancestors. Within one array remove the larger index first.
            targets.sort_unstable_by(|a, b| {
                let (ap, ak) = a.rsplit_once('/').unwrap();
                let (bp, bk) = b.rsplit_once('/').unwrap();
                bp.len()
                    .cmp(&ap.len())
                    .then_with(|| bp.cmp(ap))
                    .then_with(|| bk.len().cmp(&ak.len()))
                    .then_with(|| bk.cmp(ak))
            });
            targets.dedup();
            let mut count = 0;
            for ptr in targets {
                let (parent, field) = ptr.rsplit_once('/').unwrap();
                match doc.pointer_mut(parent) {
                    Some(Value::Object(map)) => {
                        let field = field.replace("~1", "/").replace("~0", "~");
                        count += usize::from(map.shift_remove(&field).is_some());
                    }
                    Some(Value::Array(items)) => {
                        if let Ok(i) = field.parse::<usize>()
                            && i < items.len()
                        {
                            items.remove(i);
                            count += 1;
                        }
                    }
                    _ => {}
                }
            }
            if count == 0 {
                Ok((Change::Keep, 0))
            } else {
                Ok((Change::set(encode(&doc)?), count))
            }
        })
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn json_get_paths(
        &self,
        key: &[u8],
        paths: &[DocumentPath],
    ) -> io::Result<Option<Vec<u8>>> {
        self.json_read(key, |raw| render_paths(raw, paths))?
    }

    pub fn json_mget(
        &self,
        keys: &[&[u8]],
        path: &DocumentPath,
    ) -> io::Result<Vec<Option<Vec<u8>>>> {
        self.0.native_read_many(keys, |rows| {
            rows.iter()
                .map(|raw| {
                    // MGET treats a non-document as a miss independently for each key.
                    render_paths(
                        raw.and_then(|r| r.strip_prefix(&HEADER)),
                        std::slice::from_ref(path),
                    )
                    .or_else(|e| {
                        if e.to_string() == "ERR Path does not exist" {
                            Ok(None)
                        } else {
                            Err(e)
                        }
                    })
                })
                .collect()
        })?
    }
}

fn render_paths(raw: Option<&[u8]>, paths: &[DocumentPath]) -> io::Result<Option<Vec<u8>>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if paths.is_empty() {
        return Ok(Some(raw.to_vec()));
    }
    let doc = decode(raw)?;
    let modern = paths.iter().any(DocumentPath::modern);
    #[derive(serde::Serialize)]
    #[serde(untagged)]
    enum Selection<'a> {
        Many(Vec<&'a Value>),
        One(&'a Value),
    }
    let mut object = std::collections::BTreeMap::new();
    for path in paths {
        let nodes = path.select(&doc, path.steps.len())?;
        let value = if modern {
            Selection::Many(nodes.into_iter().map(|(_, v)| v).collect())
        } else {
            Selection::One(
                nodes
                    .first()
                    .ok_or_else(|| invalid("ERR Path does not exist"))?
                    .1,
            )
        };
        if paths.len() == 1 {
            return to_bytes(&value).map(Some);
        }
        object.insert(path.source.as_str(), value);
    }
    to_bytes(&object).map(Some)
}

struct BoundedDocument(Vec<u8>);
impl io::Write for BoundedDocument {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES.saturating_sub(self.0.len()) {
            return Err(invalid("ERR JSON output exceeds limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn to_bytes<T: serde::Serialize>(value: &T) -> io::Result<Vec<u8>> {
    let mut sink = BoundedDocument(Vec::new());
    serde_json::to_writer(&mut sink, value).map_err(json_error)?;
    Ok(sink.0)
}

/// A path operation stages all edits in a private document and publishes once.
pub enum JsonEdit {
    Clear,
    Toggle,
    AppendString(String),
    Append(Vec<Value>),
    Insert(i64, Vec<Value>),
    Pop(i64),
    Trim(i64, i64),
    Add(serde_json::Number),
    Multiply(serde_json::Number),
    Power(serde_json::Number),
}

fn relative(index: i64, len: usize) -> i64 {
    if index < 0 {
        (len as i64).saturating_add(index)
    } else {
        index
    }
}

impl JsonEdit {
    fn apply(&self, node: &mut Value) -> io::Result<Option<Value>> {
        let result = match self {
            Self::Clear => {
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
            Self::Toggle => {
                let Value::Bool(b) = node else {
                    return Ok(None);
                };
                *b = !*b;
                Value::from(i64::from(*b))
            }
            Self::AppendString(extra) => {
                let Value::String(s) = node else {
                    return Ok(None);
                };
                s.push_str(extra);
                Value::from(s.len())
            }
            Self::Append(more) | Self::Insert(_, more) => {
                let Some(items) = node.as_array_mut() else {
                    return Ok(None);
                };
                let index = if let Self::Insert(i, _) = self {
                    let i = relative(*i, items.len());
                    if !(0..=items.len() as i64).contains(&i) {
                        return Err(invalid("ERR index out of bounds"));
                    }
                    i as usize
                } else {
                    items.len()
                };
                items.splice(index..index, more.iter().cloned());
                Value::from(items.len())
            }
            Self::Pop(index) => {
                let Some(items) = node.as_array_mut() else {
                    return Ok(None);
                };
                if items.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let index = relative(*index, items.len()).clamp(0, items.len() as i64 - 1) as usize;
                Value::String(serde_json::to_string(&items.remove(index)).map_err(json_error)?)
            }
            Self::Trim(first, last) => {
                let Some(items) = node.as_array_mut() else {
                    return Ok(None);
                };
                let len = items.len() as i64;
                let first = relative(*first, items.len()).clamp(0, len) as usize;
                let end = relative(*last, items.len()).saturating_add(1).clamp(0, len) as usize;
                items.truncate(end);
                items.drain(..first.min(items.len()));
                Value::from(items.len())
            }
            Self::Add(arg) | Self::Multiply(arg) | Self::Power(arg) => {
                let Value::Number(old) = node else {
                    return Ok(None);
                };
                let multiply = matches!(self, Self::Multiply(_));
                let integer = old.as_i64().zip(arg.as_i64()).and_then(|(a, b)| {
                    if matches!(self, Self::Power(_)) {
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
                    serde_json::Number::from_f64(if matches!(self, Self::Power(_)) {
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

    fn inserted_bytes(&self) -> io::Result<usize> {
        match self {
            Self::AppendString(text) => Ok(text.len()),
            Self::Append(values) | Self::Insert(_, values) => {
                Ok(serde_json::to_vec(values).map_err(json_error)?.len())
            }
            _ => Ok(0),
        }
    }
}

const MAX_JSON_BYTES: usize = 64 * 1024 * 1024;

impl<B: NativeBackend> Native<B> {
    pub fn json_edit(
        &self,
        key: &[u8],
        path: &DocumentPath,
        edit: &JsonEdit,
    ) -> io::Result<Vec<Option<Value>>> {
        self.edit(key, |raw| {
            let raw = raw.ok_or_else(|| {
                invalid("ERR could not perform this operation on a key that doesn't exist")
            })?;
            let mut doc = decode(body(raw)?)?;
            let targets = path.select(&doc, path.steps.len())?;
            if edit.inserted_bytes()?.saturating_mul(targets.len()) > MAX_JSON_BYTES {
                return Err(invalid("ERR JSON document exceeds limit"));
            }
            let mut targets: Vec<_> = targets
                .into_iter()
                .enumerate()
                .map(|(i, (ptr, _))| (i, ptr))
                .collect();
            let mut output = vec![None; targets.len()];
            targets.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
            let mut changed = false;
            for (i, p) in targets {
                if let Some(node) = doc.pointer_mut(&p) {
                    output[i] = edit.apply(node)?;
                    changed |= output[i].is_some();
                }
            }
            Ok((
                if changed {
                    Change::set(encode(&doc)?)
                } else {
                    Change::Keep
                },
                output,
            ))
        })
    }
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Some(fields) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Default::default());
    }
    let obj = target.as_object_mut().unwrap();
    for (field, value) in fields {
        if value.is_null() {
            obj.shift_remove(field);
        } else {
            merge_patch(obj.entry(field).or_insert(Value::Null), value);
        }
    }
}

// RedisJSON resolves every MSET path on the original document, then applies those
// actions in argument order. A later action may therefore find its target gone.
enum SetPlan {
    Root,
    Replace(Vec<String>),
    Insert { parents: Vec<String>, leaf: String },
    Skip,
}

impl SetPlan {
    fn prepare(doc: Option<&Value>, path: &DocumentPath, mode: JsonSetMode) -> io::Result<Self> {
        if path.steps.is_empty() {
            return Ok(
                if (doc.is_none() && mode == JsonSetMode::Xx)
                    || (doc.is_some() && mode == JsonSetMode::Nx)
                {
                    Self::Skip
                } else {
                    Self::Root
                },
            );
        }
        let Some(doc) = doc else {
            return if mode == JsonSetMode::Xx {
                Ok(Self::Skip)
            } else {
                Err(invalid("ERR new objects must be created at the root"))
            };
        };
        if mode == JsonSetMode::Nx && !path.static_path {
            return Err(invalid("ERR wrong static path"));
        }
        let mut targets: Vec<_> = path
            .select(doc, path.steps.len())?
            .into_iter()
            .map(|p| p.0)
            .collect();
        if !targets.is_empty() {
            targets.sort_by_key(|p| std::cmp::Reverse(p.len()));
            return Ok(if mode == JsonSetMode::Nx {
                Self::Skip
            } else {
                Self::Replace(targets)
            });
        }
        if mode == JsonSetMode::Xx {
            return Ok(Self::Skip);
        }
        if !path.static_path {
            return Err(invalid("ERR wrong static path"));
        }
        let parents = path.select(doc, path.steps.len() - 1)?;
        if path.index.is_some() && parents.iter().any(|p| p.1.is_array()) {
            return Err(invalid("ERR array index out of range"));
        }
        let Some(leaf) = path.leaf.as_ref() else {
            return Ok(Self::Skip);
        };
        let parents = parents
            .into_iter()
            .filter(|p| p.1.is_object())
            .map(|p| p.0)
            .collect();
        Ok(Self::Insert {
            parents,
            leaf: leaf.clone(),
        })
    }

    fn apply(
        &self,
        doc: &mut Option<Value>,
        value: &Value,
        input_bytes: usize,
        merge: bool,
    ) -> io::Result<bool> {
        let mut changed = false;
        match self {
            Self::Skip => (),
            Self::Root => {
                if let Some(existing) = doc
                    && merge
                {
                    merge_patch(existing, value)
                } else {
                    *doc = Some(value.clone())
                }
                changed = true;
            }
            Self::Replace(paths) | Self::Insert { parents: paths, .. } => {
                if paths.len().saturating_mul(input_bytes) > MAX_JSON_BYTES {
                    return Err(invalid("ERR JSON document exceeds limit"));
                }
                let Some(doc) = doc else { return Ok(false) };
                for ptr in paths {
                    let Some(node) = doc.pointer_mut(ptr) else {
                        continue;
                    };
                    if let Self::Insert { leaf, .. } = self {
                        if let Some(obj) = node.as_object_mut()
                            && !obj.contains_key(leaf)
                        {
                            obj.insert(leaf.clone(), value.clone());
                            changed = true;
                        }
                    } else {
                        if merge {
                            merge_patch(node, value)
                        } else {
                            *node = value.clone()
                        }
                        changed = true;
                    }
                }
            }
        }
        Ok(changed)
    }
}

/// Validate and project one atomic JSON.MSET. Slots are indices into the locked originals.
pub fn json_mset_changes(
    original: &[Option<crate::EntryRef<'_, [u8]>>],
    ops: &[(usize, DocumentPath, &[u8])],
) -> io::Result<(Vec<crate::TransactionEdit>, bool)> {
    let mut documents: Vec<Option<Value>> = (0..original.len()).map(|_| None).collect();
    let mut loaded = vec![false; original.len()];
    let mut dirty = vec![false; original.len()];
    let mut actions = Vec::with_capacity(ops.len());
    for (slot, path, input) in ops {
        if *slot >= original.len() {
            return Err(invalid("invalid JSON batch slot"));
        }
        if !loaded[*slot] {
            documents[*slot] = original[*slot]
                .map(|e| body(e.value).and_then(decode))
                .transpose()?;
            loaded[*slot] = true;
        }
        let value = decode(input)?;
        let plan = SetPlan::prepare(documents[*slot].as_ref(), path, JsonSetMode::Set)?;
        actions.push((*slot, plan, value, input.len()));
    }
    let mut complete = true;
    for (slot, plan, value, bytes) in actions {
        let changed = plan.apply(&mut documents[slot], &value, bytes, false)?;
        complete &= changed;
        dirty[slot] |= changed;
    }
    let edits = documents
        .into_iter()
        .enumerate()
        .map(|(i, doc)| {
            let change = if dirty[i] {
                Change::Put {
                    value: encode(&doc.unwrap())?,
                    expires_at: original[i].and_then(|e| e.expires_at),
                }
            } else {
                Change::Keep
            };
            Ok(change.into())
        })
        .collect::<io::Result<_>>()?;
    Ok((edits, complete))
}
