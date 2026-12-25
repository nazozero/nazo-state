//! JSON documents use a separate value tag in the ordinary keyspace.
//! Keep the compact document directly readable at the root. Parse only for path operations.
use super::{Change, ESC, Native, NativeBackend, invalid};
use serde_json::Value;
use serde_json_path::{JsonPath, NormalizedPath, PathElement};
use std::{
    borrow::{Borrow, Cow},
    io,
};
mod bson;
mod projection;
#[cfg(test)]
#[path = "../../tests/unit/native/json/selection_tests.rs"]
mod selection_tests;
mod serialization;
#[cfg(test)]
#[path = "../../tests/unit/native/json/tests.rs"]
mod tests;
mod typed;
pub use typed::JsonFloatHint;

/// Supported document input encodings. BSON uses its first document field.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum JsonFormat {
    #[default]
    Json,
    Bson,
}

/// A selected value keeps its document's physical numeric-array information.
/// RESP expansion reads the exact values; JSON rendering uses the stored kind.
pub struct JsonSelection<'a> {
    value: &'a Value,
    types: &'a std::collections::HashMap<usize, typed::Kind>,
}

impl std::ops::Deref for JsonSelection<'_> {
    type Target = Value;
    fn deref(&self) -> &Value {
        self.value
    }
}

impl<'a> JsonSelection<'a> {
    pub fn value(&self) -> &'a Value {
        self.value
    }

    /// Serialize this value without widening a typed array through another JSON tree.
    pub fn render(&self, indent: &[u8], newline: &[u8], space: &[u8]) -> io::Result<Vec<u8>> {
        self.render_bounded(indent, newline, space, MAX_JSON_BYTES)
    }

    pub fn render_bounded(
        &self,
        indent: &[u8],
        newline: &[u8],
        space: &[u8],
        limit: usize,
    ) -> io::Result<Vec<u8>> {
        render_with_limit(
            &typed::Rendered {
                value: self.value,
                types: self.types,
            },
            limit,
            [indent, newline, space],
        )
    }

    /// Bytes in this engine's encoded document value, excluding the keyspace
    /// entry and allocator overhead. Count the stream without allocating a
    /// second document, including numeric-array metadata and precision data.
    pub fn storage_size(&self) -> io::Result<usize> {
        self.storage_size_with_limit(usize::MAX)
    }

    pub fn storage_size_with_limit(&self, limit: usize) -> io::Result<usize> {
        struct Size {
            bytes: usize,
            limit: usize,
        }
        impl Size {
            fn charge(&mut self, bytes: usize) -> io::Result<()> {
                self.bytes = self
                    .bytes
                    .checked_add(bytes)
                    .filter(|n| *n <= self.limit)
                    .ok_or_else(|| crate::resource_limit("JSON path exceeds work budget"))?;
                Ok(())
            }
        }
        impl io::Write for Size {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.charge(bytes.len())?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        fn arrays(
            value: &Value,
            path_bytes: usize,
            types: &std::collections::HashMap<usize, typed::Kind>,
            found: &mut bool,
            size: &mut Size,
        ) -> io::Result<()> {
            if types.is_empty() && *found {
                return Ok(());
            }
            match value {
                Value::Array(values) => {
                    if !*found {
                        size.charge(10)?;
                        *found = true;
                    }
                    if let Some(kind) = types.get(&(value as *const Value as usize)) {
                        let width: usize = match kind {
                            typed::Kind::F16 | typed::Kind::BF16 => 2,
                            typed::Kind::F32 => 4,
                            _ => 0,
                        };
                        size.charge(
                            9usize
                                .saturating_add(path_bytes)
                                .saturating_add(width.saturating_mul(values.len())),
                        )?;
                    }
                    for (index, value) in values.iter().enumerate() {
                        arrays(
                            value,
                            path_bytes
                                .saturating_add(1)
                                .saturating_add(index_pointer_bytes(index)),
                            types,
                            found,
                            size,
                        )?;
                    }
                }
                Value::Object(values) => {
                    for (key, value) in values {
                        arrays(
                            value,
                            path_bytes
                                .saturating_add(1)
                                .saturating_add(field_pointer_bytes(key)),
                            types,
                            found,
                            size,
                        )?;
                    }
                }
                _ => (),
            }
            Ok(())
        }
        let mut size = Size { bytes: 0, limit };
        size.charge(HEADER.len())?;
        json_write(
            &mut size,
            &typed::Rendered {
                value: self.value,
                types: self.types,
            },
        )?;
        let mut found = false;
        arrays(self.value, 0, self.types, &mut found, &mut size)?;
        Ok(size.bytes)
    }
}

/// Serialize JSON using the numeric spelling exposed by RedisJSON.
pub fn json_write<W: io::Write, T: serde::Serialize + ?Sized>(
    writer: W,
    value: &T,
) -> io::Result<()> {
    serialization::write(writer, value)
}

/// Reopen serialized JSON without applying client-input number rounding again.
pub fn json_read_serialized(input: &[u8]) -> io::Result<Value> {
    serialization::read(input)
}

const HEADER: [u8; 2] = [ESC, b'j'];

fn json_error(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error.to_string())
}

fn contents(raw: &[u8]) -> io::Result<&[u8]> {
    raw.strip_prefix(&HEADER)
        .ok_or_else(|| json_error("Existing key has wrong Redis type"))
}

pub(super) fn body(raw: &[u8]) -> io::Result<&[u8]> {
    typed::body(contents(raw)?)
}

pub(super) fn document(raw: &[u8]) -> io::Result<Value> {
    Ok(typed::Document::stored(contents(raw)?)?.value)
}

/// Import RedisJSON's CBOR document while preserving numeric array kinds.
pub fn json_from_cbor(raw: &[u8]) -> io::Result<Vec<u8>> {
    typed::Document::from_cbor(raw)?.encode()
}

/// Import a plain JSON document using the same array inference as JSON.SET.
pub fn json_from_document(raw: &[u8]) -> io::Result<Vec<u8>> {
    typed::Document::parse(raw, None)?.encode()
}

/// Export the logical document and typed arrays in RedisJSON's CBOR format.
pub fn json_to_cbor(raw: &[u8]) -> io::Result<Vec<u8>> {
    json_to_cbor_bounded(raw, None)
}

/// Export with a concrete output budget; the native serializer stops before copying an oversized typed payload.
pub fn json_to_cbor_bounded(raw: &[u8], limit: Option<usize>) -> io::Result<Vec<u8>> {
    typed::Document::stored(contents(raw)?)?.cbor(limit)
}

#[cfg(feature = "search")]
pub(super) enum ProjectedField {
    Null,
    Number(serde_json::Number),
    Bytes(Vec<u8>),
}

#[cfg(feature = "search")]
pub(super) fn project_field(raw: &[u8], path: &DocumentPath) -> io::Result<Option<ProjectedField>> {
    let doc = typed::Document::stored(contents(raw)?)?;
    let selected =
        path.select_locations::<usize>(&doc.value, path.steps.len(), &path.types_for(&doc))?;
    let Some((_, value)) = selected.first() else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(ProjectedField::Null));
    }
    if let Value::String(value) = value {
        return Ok(Some(ProjectedField::Bytes(value.as_bytes().to_vec())));
    }
    if let Value::Number(value) = value {
        return Ok(Some(ProjectedField::Number(value.clone())));
    }
    let types = doc.types();
    to_bytes(&typed::Rendered {
        value,
        types: &types,
    })
    .map(|bytes| Some(ProjectedField::Bytes(bytes)))
}

#[cfg(feature = "search")]
pub(super) fn project_fields(raw: &[u8], path: &DocumentPath) -> io::Result<Option<Vec<u8>>> {
    let doc = typed::Document::stored(contents(raw)?)?;
    let selected =
        path.select_locations::<usize>(&doc.value, path.steps.len(), &path.types_for(&doc))?;
    if selected.is_empty() {
        return Ok(None);
    }
    let types = doc.types();
    let values: Vec<_> = selected
        .iter()
        .map(|(_, value)| typed::Rendered {
            value,
            types: &types,
        })
        .collect();
    to_bytes(&values).map(Some)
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
    steps: Vec<PathStep>,
    leaf: Option<String>,
    index: Option<i64>,
    static_path: bool,
    projection: Option<Box<projection::Expr>>,
    limits: Option<SelectionLimits>,
}

#[derive(Clone, Copy)]
struct SelectionLimits {
    work: usize,
    bytes: usize,
}

#[derive(Clone, Copy)]
struct SelectCost {
    recursive: bool,
    selectors: usize,
    enumerates: bool,
    predicate: bool,
}

impl SelectCost {
    fn new(step: &str) -> Self {
        // The existing parser already isolates one selector segment. Count
        // separators outside quotes rather than interpreting selector text.
        let mut quote = None;
        let mut escaped = false;
        let mut selectors = 1usize;
        let mut enumerates = false;
        let mut predicate = false;
        for byte in step.bytes() {
            if escaped {
                escaped = false;
            } else if let Some(q) = quote {
                if byte == b'\\' {
                    escaped = true;
                } else if byte == q {
                    quote = None;
                }
            } else {
                match byte {
                    b'\'' | b'"' => quote = Some(byte),
                    b',' => selectors += 1,
                    b'*' | b':' => enumerates = true,
                    b'?' => predicate = true,
                    _ => (),
                }
            }
        }
        Self {
            recursive: step.starts_with(".."),
            selectors,
            enumerates,
            predicate,
        }
    }

    fn charge(self, node: &Value, work: &mut usize, limit: usize) -> io::Result<()> {
        fn visit(
            cost: SelectCost,
            node: &Value,
            depth: usize,
            work: &mut usize,
            limit: usize,
        ) -> io::Result<()> {
            let children = match node {
                Value::Array(values) => values.len(),
                Value::Object(values) => values.len(),
                _ => 0,
            };
            let fanout = if cost.enumerates { children.max(1) } else { 1 };
            // Recursive located queries clone the current location as they
            // traverse, even when a name selector never matches.
            let charge = cost
                .selectors
                .saturating_mul(fanout)
                .saturating_mul(depth + 1);
            *work = work.saturating_add(charge);
            if *work > limit {
                return Err(crate::resource_limit("JSON path exceeds work budget"));
            }
            if cost.recursive {
                match node {
                    Value::Array(values) => {
                        for value in values {
                            visit(cost, value, depth + 1, work, limit)?;
                        }
                    }
                    Value::Object(values) => {
                        for value in values.values() {
                            visit(cost, value, depth + 1, work, limit)?;
                        }
                    }
                    _ => (),
                }
            }
            Ok(())
        }
        visit(self, node, 0, work, limit)
    }
}

enum PathStep {
    Select {
        query: JsonPath,
        cost: SelectCost,
    },
    Filter {
        predicate: Box<projection::Predicate>,
        recursive: bool,
    },
}

// Mutation targets need their JSON pointers. Read selections only need the
// encoded pointer lengths to enforce the same cumulative traversal budget.
// Both representations use the evaluator below, including its exact ordering.
trait SelectionLocation: Default + Clone {
    fn step(&self, suffix: &NormalizedPath<'_>, bytes: &mut usize) -> io::Result<Self>;
    fn child(&self, field: Option<&str>, index: usize, bytes: &mut usize) -> io::Result<Self>;
}

fn account_path(bytes: &mut usize, prefix: usize, suffix: usize) -> io::Result<usize> {
    *bytes = bytes.saturating_add(prefix).saturating_add(suffix);
    if *bytes > MAX_JSON_BYTES {
        return Err(invalid("ERR JSON path result exceeds budget"));
    }
    Ok(prefix.saturating_add(suffix))
}

impl SelectionLocation for String {
    fn step(&self, suffix: &NormalizedPath<'_>, bytes: &mut usize) -> io::Result<Self> {
        let suffix = suffix.to_json_pointer();
        account_path(bytes, self.len(), suffix.len())?;
        Ok(format!("{self}{suffix}"))
    }

    fn child(&self, field: Option<&str>, index: usize, bytes: &mut usize) -> io::Result<Self> {
        let path = match field {
            Some(field) => format!("{self}/{}", field.replace('~', "~0").replace('/', "~1")),
            None => format!("{self}/{index}"),
        };
        account_path(bytes, path.len(), 0)?;
        Ok(path)
    }
}

fn field_pointer_bytes(field: &str) -> usize {
    field.len()
        + field
            .bytes()
            .filter(|&byte| matches!(byte, b'~' | b'/'))
            .count()
}

fn index_pointer_bytes(index: usize) -> usize {
    index.checked_ilog10().unwrap_or(0) as usize + 1
}

impl SelectionLocation for usize {
    fn step(&self, suffix: &NormalizedPath<'_>, bytes: &mut usize) -> io::Result<Self> {
        let suffix = suffix.iter().fold(0usize, |length, element| {
            let part = match element {
                PathElement::Name(field) => field_pointer_bytes(field),
                PathElement::Index(index) => index_pointer_bytes(*index),
            };
            length.saturating_add(1).saturating_add(part)
        });
        account_path(bytes, *self, suffix)
    }

    fn child(&self, field: Option<&str>, index: usize, bytes: &mut usize) -> io::Result<Self> {
        let suffix = field.map_or_else(|| index_pointer_bytes(index), field_pointer_bytes);
        account_path(bytes, *self, suffix.saturating_add(1))
    }
}

impl DocumentPath {
    pub fn is_legacy_syntax(raw: &[u8]) -> io::Result<bool> {
        let text =
            std::str::from_utf8(raw).map_err(|_| invalid("Couldn't parse as UTF-8 string"))?;
        Ok(!projection::modern(text))
    }

    pub fn parse(raw: &[u8]) -> io::Result<Self> {
        let source = std::str::from_utf8(raw).map_err(|_| invalid("ERR invalid JSON path"))?;
        let modern = projection::modern(source);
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
        let mut parsed = if projection::looks_computed(&path) {
            match projection::parse(&path)? {
                projection::Expr::Path(path) => path,
                expr => Self {
                    source: String::new(),
                    modern,
                    steps: Vec::new(),
                    leaf: None,
                    index: None,
                    static_path: false,
                    projection: Some(Box::new(expr)),
                    limits: None,
                },
            }
        } else {
            Self::parse_plain(&path)?
        };
        parsed.source = source.to_owned();
        parsed.modern = modern;
        Ok(parsed)
    }

    fn parse_plain(path: &str) -> io::Result<Self> {
        let bytes = path.as_bytes();
        let mut pos = 1;
        let mut steps = Vec::new();
        let mut leaf = None;
        let mut index = None;
        let mut static_path = true;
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
                    if bytes.last() == Some(&b'[') {
                        return Err(json_error(format!(
                            "Error occurred at position {pos}, Error at position {pos}: expected one of the following: '<string>[,<string>,...]', '<number>', ['start:end:steps'], '*'"
                        )));
                    }
                    return Err(invalid("ERR incomplete JSON path"));
                }
            }
            if start == pos || steps.len() >= 128 {
                return Err(invalid("ERR invalid or oversized JSON path"));
            }
            let step = &path[start..pos];
            let recursive = step.starts_with("..");
            if let Some(filter) = step
                .strip_prefix("..")
                .unwrap_or(step)
                .strip_prefix('[')
                .map(|s| s.trim_start_matches(' '))
                .and_then(|s| s.strip_prefix('?'))
            {
                let filter = filter
                    .strip_suffix(']')
                    .ok_or_else(|| invalid("ERR incomplete JSON path"))?;
                steps.push(PathStep::Filter {
                    predicate: Box::new(projection::parse_predicate(
                        filter,
                        pos - 1 - filter.len(),
                    )?),
                    recursive,
                });
                leaf = None;
                index = None;
                static_path = false;
                continue;
            }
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
            let parsed = JsonPath::parse(&format!("${step}")).or_else(|error| {
                leaf.as_ref()
                    .filter(|field| {
                        step.starts_with('.')
                            && field.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || b"-_`+#%$^/:".contains(&byte)
                            })
                    })
                    .map_or(Err(error), |field| {
                        JsonPath::parse(&format!("$[{}]", serde_json::to_string(field).unwrap()))
                    })
            });
            steps.push(PathStep::Select {
                query: parsed.map_err(json_error)?,
                cost: SelectCost::new(step),
            });
        }
        Ok(Self {
            source: path.to_owned(),
            modern: true,
            steps,
            leaf,
            index,
            static_path,
            projection: None,
            limits: None,
        })
    }
    pub fn modern(&self) -> bool {
        self.modern
    }
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn computed(&self) -> bool {
        self.projection.is_some()
    }

    /// A singular path keeps text-array positions in a defined order.
    /// Wildcards, recursive descent, filters and unions do not.
    pub fn has_defined_order(&self) -> bool {
        self.static_path && self.projection.is_none()
    }

    /// Apply the caller's resource budget to the existing native selection
    /// evaluator. Plain wildcard, slice, union and recursive paths are
    /// admitted by their actual bounded traversal, not a command whitelist.
    pub fn limit_selection(&mut self, work: usize, bytes: usize) -> io::Result<()> {
        // Expression evaluation can issue nested queries and must be charged
        // across them; do not admit it under a per-segment bound alone.
        if self.computed()
            || self.steps.iter().any(|step| match step {
                PathStep::Filter { .. } => true,
                PathStep::Select { cost, .. } => cost.predicate,
            })
        {
            return Err(crate::resource_limit("JSON expression exceeds work budget"));
        }
        self.limits = Some(SelectionLimits { work, bytes });
        Ok(())
    }

    fn mutation_limits(&self) -> Option<SelectionLimits> {
        // Static commands retain their established transaction commit boundary.
        // Additional limits apply to fanout mutations.
        self.limits.filter(|_| !self.has_defined_order())
    }

    fn addressable(&self) -> io::Result<()> {
        if self.computed() {
            Err(invalid(projection::READ_ONLY))
        } else {
            Ok(())
        }
    }

    pub fn matches<'a>(&self, doc: &'a Value) -> io::Result<Vec<&'a Value>> {
        self.matches_typed(doc, &std::collections::HashMap::new())
    }

    fn matches_typed<'a>(
        &self,
        doc: &'a Value,
        types: &std::collections::HashMap<usize, typed::Kind>,
    ) -> io::Result<Vec<&'a Value>> {
        Ok(self
            .select_locations::<usize>(doc, self.steps.len(), types)?
            .into_iter()
            .map(|(_, value)| value)
            .collect())
    }
    fn types_for(&self, doc: &typed::Document) -> std::collections::HashMap<usize, typed::Kind> {
        if self
            .steps
            .iter()
            .any(|step| matches!(step, PathStep::Filter { .. }))
        {
            doc.types()
        } else {
            std::collections::HashMap::new()
        }
    }
    fn select_typed<'a>(
        &self,
        doc: &'a Value,
        steps: usize,
        types: &std::collections::HashMap<usize, typed::Kind>,
    ) -> io::Result<Vec<(String, &'a Value)>> {
        self.select_locations(doc, steps, types)
    }

    fn select_locations<'a, L: SelectionLocation>(
        &self,
        doc: &'a Value,
        steps: usize,
        types: &std::collections::HashMap<usize, typed::Kind>,
    ) -> io::Result<Vec<(L, &'a Value)>> {
        self.addressable()?;
        let mut values = vec![(L::default(), doc)];
        let mut work: usize = 0;
        let mut path_bytes: usize = 0;
        for step in &self.steps[..steps] {
            let evaluator = matches!(step, PathStep::Filter { .. })
                .then(|| projection::FilterEvaluator::new(doc, types));
            let mut next = Vec::new();
            for (prefix, value) in values {
                match step {
                    PathStep::Select { query, cost } => {
                        if let Some(limits) = self.limits {
                            // query_located materializes its matches. Charge
                            // visits and worst selector fanout before that
                            // allocation, not only after receiving the list.
                            cost.charge(value, &mut work, limits.work)?;
                        }
                        let matches = query.query_located(value);
                        work = work.saturating_add(1 + matches.len());
                        if work > self.limits.map_or(1_000_000, |limits| limits.work) {
                            return Err(invalid("ERR JSON path result exceeds budget"));
                        }
                        for item in matches.iter() {
                            let location = prefix.step(item.location(), &mut path_bytes)?;
                            if self.limits.is_some_and(|limits| path_bytes > limits.bytes) {
                                return Err(crate::resource_limit("JSON path exceeds work budget"));
                            }
                            next.push((location, item.node()));
                        }
                    }
                    PathStep::Filter {
                        predicate,
                        recursive,
                    } => {
                        let mut containers = vec![(prefix, value)];
                        while let Some((prefix, value)) = containers.pop() {
                            let mut descendants = Vec::new();
                            let mut visit = |field: Option<&str>,
                                             index: usize,
                                             value: &'a Value|
                             -> io::Result<()> {
                                work = work.saturating_add(1);
                                if work > 1_000_000 {
                                    return Err(invalid("ERR JSON path result exceeds budget"));
                                }
                                let matched =
                                    evaluator.as_ref().unwrap().matches(predicate, value)?;
                                let descend = *recursive && (value.is_array() || value.is_object());
                                if !matched && !descend {
                                    return Ok(());
                                }
                                let path = prefix.child(field, index, &mut path_bytes)?;
                                if matched && descend {
                                    next.push((path.clone(), value));
                                    descendants.push((path, value));
                                } else if matched {
                                    next.push((path, value));
                                } else {
                                    descendants.push((path, value));
                                }
                                Ok(())
                            };
                            match value {
                                Value::Array(values) => {
                                    for (index, value) in values.iter().enumerate() {
                                        visit(None, index, value)?;
                                    }
                                }
                                Value::Object(values) => {
                                    for (key, value) in values {
                                        visit(Some(key), 0, value)?;
                                    }
                                }
                                _ => {}
                            }
                            containers.extend(descendants.into_iter().rev());
                        }
                    }
                }
            }
            values = next;
        }
        Ok(values)
    }
}

impl<B: NativeBackend> Native<B> {
    /// A RedisJSON write-open invalidates observers even when validation fails
    /// or the edit keeps its bytes. Publish that event in the same locked
    /// transaction as validation, preserving both WAL ordering and the value.
    fn modify_json<R>(
        &self,
        key: &[u8],
        run: impl FnOnce(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R)>,
    ) -> io::Result<R> {
        self.0.native_indexed_transaction(&[key], |entries| {
            let original = entries[0];
            let (edit, result) = match run(original.map(|entry| entry.value)) {
                Ok((Change::Keep, result)) => (crate::TransactionEdit::Touch, Ok(result)),
                Ok((mut change, result)) => {
                    if let Change::Put { expires_at, .. } = &mut change {
                        *expires_at = original.and_then(|entry| entry.expires_at);
                    }
                    (change.into(), Ok(result))
                }
                Err(error) => (crate::TransactionEdit::Touch, Err(error)),
            };
            Ok((vec![edit], result))
        })?
    }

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
        self.0.native_read(key, |raw| {
            let Some(raw) = raw else {
                return Ok(f(None));
            };
            let doc = typed::Document::stored(contents(raw)?)?;
            let nodes = path.matches_typed(&doc.value, &path.types_for(&doc))?;
            Ok(f(Some(&nodes)))
        })?
    }

    /// Inspect exact logical values, including the values of typed array
    /// elements which can differ from their short whole-array display.
    pub fn json_inspect<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<&Value>) -> R,
    ) -> io::Result<R> {
        self.0.native_read(key, |raw| {
            let doc = raw.map(document).transpose()?;
            Ok(f(doc.as_ref()))
        })?
    }

    pub fn json_set(
        &self,
        key: &[u8],
        path: &DocumentPath,
        json: &[u8],
        mode: JsonSetMode,
    ) -> io::Result<bool> {
        self.json_set_with_hint(key, path, json, mode, None)
    }

    pub fn json_set_with_hint(
        &self,
        key: &[u8],
        path: &DocumentPath,
        json: &[u8],
        mode: JsonSetMode,
        hint: Option<JsonFloatHint>,
    ) -> io::Result<bool> {
        self.json_set_with_options(key, path, json, mode, JsonFormat::Json, hint)
    }

    pub fn json_set_with_options(
        &self,
        key: &[u8],
        path: &DocumentPath,
        input: &[u8],
        mode: JsonSetMode,
        format: JsonFormat,
        hint: Option<JsonFloatHint>,
    ) -> io::Result<bool> {
        self.set_or_merge(key, path, input, mode, false, (format, hint))
    }

    /// Apply RFC 7396 to existing values selected by the path.
    pub fn json_merge(&self, key: &[u8], path: &DocumentPath, patch: &[u8]) -> io::Result<bool> {
        self.json_merge_with_format(key, path, patch, JsonFormat::Json)
    }

    pub fn json_merge_with_format(
        &self,
        key: &[u8],
        path: &DocumentPath,
        patch: &[u8],
        format: JsonFormat,
    ) -> io::Result<bool> {
        self.set_or_merge(key, path, patch, JsonSetMode::Set, true, (format, None))
    }

    fn set_or_merge(
        &self,
        key: &[u8],
        path: &DocumentPath,
        raw_json: &[u8],
        mode: JsonSetMode,
        merge: bool,
        options: (JsonFormat, Option<JsonFloatHint>),
    ) -> io::Result<bool> {
        self.modify_json(key, |raw| {
            let bytes = raw.map(contents).transpose()?;
            std::str::from_utf8(raw_json)
                .map_err(|_| json_error("Couldn't parse as UTF-8 string"))?;
            let converted;
            let input = if options.0 == JsonFormat::Bson {
                converted = bson::json(raw_json)?;
                &converted
            } else {
                raw_json
            };
            let value = typed::Document::parse(input, options.1)?;
            path.addressable()?;
            if path.steps.is_empty() && !merge {
                if (bytes.is_some() && mode == JsonSetMode::Nx)
                    || (bytes.is_none() && mode == JsonSetMode::Xx)
                {
                    return Ok((Change::Keep, false));
                }
                return Ok((Change::set(value.encode()?), true));
            }
            let mut doc = bytes.map(typed::Document::stored).transpose()?;
            let plan = SetPlan::prepare(doc.as_ref(), path, mode)?;
            let limits = path.mutation_limits();
            let input_bytes = if limits.is_some() {
                input.len()
            } else {
                raw_json.len()
            };
            if plan.apply(&mut doc, &value, input_bytes, merge, limits)? {
                Ok((
                    Change::set(
                        doc.as_ref()
                            .expect("updated document")
                            .encode_scoped(limits.map(|limit| limit.bytes))?,
                    ),
                    true,
                ))
            } else {
                Ok((Change::Keep, false))
            }
        })
    }

    pub fn json_del(&self, key: &[u8], path: &DocumentPath) -> io::Result<usize> {
        self.modify_json(key, |raw| {
            let Some(raw) = raw.map(contents).transpose()? else {
                return Ok((Change::Keep, 0));
            };
            path.addressable()?;
            if path.steps.is_empty() {
                return Ok((Change::Delete, 1));
            }
            let mut doc = typed::Document::stored(raw)?;
            let mut targets: Vec<_> = path
                .select_typed(&doc.value, path.steps.len(), &path.types_for(&doc))?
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
            let limits = path.mutation_limits();
            if let Some(limits) = limits {
                let mut work = 0usize;
                for target in &targets {
                    let (parent, _) = target.rsplit_once('/').unwrap();
                    let parent_members = match doc.value.pointer(parent) {
                        Some(Value::Array(items)) => items.len(),
                        Some(Value::Object(fields)) => fields.len(),
                        _ => 0,
                    };
                    work = work
                        .saturating_add(1 + parent_members)
                        .saturating_add(doc.arrays.len());
                    if work > limits.work {
                        return Err(crate::resource_limit("JSON mutation exceeds work budget"));
                    }
                }
            }
            let mut count = 0;
            for ptr in targets {
                let (parent, field) = ptr.rsplit_once('/').unwrap();
                let mut removed = false;
                let mut array_index = None;
                match doc.value.pointer_mut(parent) {
                    Some(Value::Object(map)) => {
                        let field = field.replace("~1", "/").replace("~0", "~");
                        removed = map.shift_remove(&field).is_some();
                    }
                    Some(Value::Array(items)) => {
                        if let Ok(i) = field.parse::<usize>()
                            && i < items.len()
                        {
                            items.remove(i);
                            removed = true;
                            array_index = Some(i);
                        }
                    }
                    _ => {}
                }
                if removed {
                    count += 1;
                    if let Some(index) = array_index {
                        doc.shift(parent, index, index + 1, 0);
                    } else {
                        doc.remove_types(&ptr);
                    }
                }
            }
            if count == 0 {
                Ok((Change::Keep, 0))
            } else {
                let empty = match &doc.value {
                    Value::Array(values) => values.is_empty(),
                    Value::Object(values) => values.is_empty(),
                    _ => false,
                };
                Ok((
                    if empty {
                        Change::Delete
                    } else {
                        Change::set(doc.encode_scoped(limits.map(|limit| limit.bytes))?)
                    },
                    count,
                ))
            }
        })
    }
}

impl<B: NativeBackend> Native<B> {
    /// Parse client paths only after finding a JSON document, under the same
    /// read guard. This preserves missing-key replies without a second lookup.
    pub fn json_get_paths_raw(&self, key: &[u8], paths: &[&[u8]]) -> io::Result<Option<Vec<u8>>> {
        self.json_get_paths_raw_scoped(key, paths, None, [b""; 3])
    }

    /// Use the same parser and renderer while bounding materialization to one
    /// ordered selection per path within the caller's snapshot budget.
    pub fn json_get_paths_raw_bounded(
        &self,
        key: &[u8],
        paths: &[&[u8]],
        max_bytes: usize,
        max_work: usize,
    ) -> io::Result<Option<Vec<u8>>> {
        self.json_get_paths_raw_scoped(
            key,
            paths,
            Some(SelectionLimits {
                work: max_work,
                bytes: max_bytes,
            }),
            [b""; 3],
        )
    }

    /// Render the same typed selections directly with the requested textual
    /// formatting. No intermediate JSON string parse is needed.
    pub fn json_get_paths_raw_formatted(
        &self,
        key: &[u8],
        paths: &[&[u8]],
        formatting: [&[u8]; 3],
        limits: Option<(usize, usize)>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.json_get_paths_raw_scoped(
            key,
            paths,
            limits.map(|(bytes, work)| SelectionLimits { work, bytes }),
            formatting,
        )
    }

    #[inline]
    fn json_get_paths_raw_scoped(
        &self,
        key: &[u8],
        paths: &[&[u8]],
        limits: Option<SelectionLimits>,
        formatting: [&[u8]; 3],
    ) -> io::Result<Option<Vec<u8>>> {
        self.0.native_read(key, |raw| {
            let Some(raw) = raw else {
                return Ok(None);
            };
            contents(raw)?;
            let mut paths = paths
                .iter()
                .map(|raw| DocumentPath::parse(raw))
                .collect::<io::Result<Vec<_>>>()?;
            if let Some(limits) = limits {
                if raw.len() > limits.bytes {
                    return Err(crate::resource_limit("JSON path exceeds work budget"));
                }
                let n = paths.len().max(1);
                for path in &mut paths {
                    path.limit_selection(limits.work / n, limits.bytes)?;
                }
            }
            render_paths(
                Some(raw),
                &paths,
                MissingPath::Error,
                limits.map_or(MAX_JSON_BYTES, |limits| limits.bytes),
                formatting,
            )
        })?
    }

    /// Borrow ordinary selections and expose owned computed values together,
    /// keeping every path in one key snapshot. The callback must not re-enter
    /// storage while its read guard is held.
    pub fn json_selections<R>(
        &self,
        key: &[u8],
        raw_paths: &[&[u8]],
        visit: impl FnOnce(Option<(&[DocumentPath], &[Vec<JsonSelection<'_>>])>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.json_selections_with_limits(key, raw_paths, None, visit)
    }

    pub fn json_selections_with_limits<R>(
        &self,
        key: &[u8],
        raw_paths: &[&[u8]],
        limits: Option<(usize, usize)>,
        visit: impl FnOnce(Option<(&[DocumentPath], &[Vec<JsonSelection<'_>>])>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_read(key, |raw| {
            let Some(raw) = raw else {
                return visit(None);
            };
            let contents = contents(raw)?;
            let mut paths = raw_paths
                .iter()
                .map(|raw| DocumentPath::parse(raw))
                .collect::<io::Result<Vec<_>>>()?;
            if let Some((bytes, work)) = limits {
                if raw.len() > bytes {
                    return Err(crate::resource_limit("JSON path exceeds work budget"));
                }
                let n = paths.len().max(1);
                for path in &mut paths {
                    path.limit_selection(work / n, bytes)?;
                }
            }
            let doc = typed::Document::stored(contents)?;
            let types = doc.types();
            let computed = paths
                .iter()
                .map(|path| {
                    path.projection
                        .as_ref()
                        .map(|expr| expr.outputs(&doc.value, &types))
                        .transpose()
                })
                .collect::<io::Result<Vec<_>>>()?;
            let views = paths
                .iter()
                .zip(&computed)
                .map(|(path, computed)| {
                    let values = computed.as_ref().map_or_else(
                        || path.matches_typed(&doc.value, &types),
                        |values| Ok(values.iter().collect()),
                    )?;
                    Ok(values
                        .into_iter()
                        .map(|value| JsonSelection {
                            value,
                            types: &types,
                        })
                        .collect())
                })
                .collect::<io::Result<Vec<_>>>()?;
            visit(Some((&paths, &views)))
        })?
    }

    pub fn json_get_paths(
        &self,
        key: &[u8],
        paths: &[DocumentPath],
    ) -> io::Result<Option<Vec<u8>>> {
        self.0.native_read(key, |raw| {
            render_paths(raw, paths, MissingPath::Error, MAX_JSON_BYTES, [b""; 3])
        })?
    }

    pub fn json_mget(
        &self,
        keys: &[&[u8]],
        path: &DocumentPath,
    ) -> io::Result<Vec<Option<Vec<u8>>>> {
        self.json_mget_with_limit(keys, path, usize::MAX)
    }

    /// Bound the materialized reply while retaining the same atomic read.
    pub fn json_mget_with_limit(
        &self,
        keys: &[&[u8]],
        path: &DocumentPath,
        limit: usize,
    ) -> io::Result<Vec<Option<Vec<u8>>>> {
        self.0.native_read_many(keys, |rows| {
            if limit != usize::MAX
                && rows
                    .iter()
                    .flatten()
                    .fold(0usize, |sum, raw| sum.saturating_add(raw.len()))
                    > limit
            {
                return Err(crate::resource_limit("JSON path exceeds work budget"));
            }
            let mut size = 0usize;
            rows.iter()
                .map(|raw| {
                    let value = render_paths(
                        (*raw).filter(|r| r.starts_with(&HEADER)),
                        std::slice::from_ref(path),
                        MissingPath::Null,
                        limit.saturating_sub(size).min(MAX_JSON_BYTES),
                        [b""; 3],
                    )?;
                    size = size.saturating_add(value.as_ref().map_or(0, Vec::len));
                    if size > limit {
                        return Err(invalid("ERR JSON reply exceeds limit"));
                    }
                    Ok(value)
                })
                .collect()
        })?
    }
}

enum MissingPath {
    Error,
    Null,
}

fn render_paths(
    raw: Option<&[u8]>,
    paths: &[DocumentPath],
    missing: MissingPath,
    output_limit: usize,
    formatting: [&[u8]; 3],
) -> io::Result<Option<Vec<u8>>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if paths.is_empty() {
        let bytes = body(raw)?;
        if bytes.len() > output_limit {
            return Err(invalid("ERR JSON output exceeds limit"));
        }
        return Ok(Some(bytes.to_vec()));
    }
    let doc = typed::Document::stored(contents(raw)?)?;
    let types = doc.types();
    let modern = paths.iter().any(DocumentPath::modern);
    #[derive(serde::Serialize)]
    #[serde(untagged)]
    enum Selection<'a> {
        Many(Vec<typed::Rendered<'a>>),
        One(typed::Rendered<'a>),
        Computed(Vec<Value>),
    }
    let mut object = std::collections::BTreeMap::new();
    for path in paths {
        let value = if let Some(expression) = &path.projection {
            Selection::Computed(expression.outputs(&doc.value, &types)?)
        } else if modern {
            Selection::Many(
                path.select_locations::<usize>(&doc.value, path.steps.len(), &types)?
                    .into_iter()
                    .map(|(_, value)| typed::Rendered {
                        value,
                        types: &types,
                    })
                    .collect(),
            )
        } else {
            let Some((_, value)) = path
                .select_locations::<usize>(&doc.value, path.steps.len(), &types)?
                .into_iter()
                .next()
            else {
                return match missing {
                    MissingPath::Null => Ok(None),
                    MissingPath::Error => Err(invalid("ERR Path does not exist")),
                };
            };
            Selection::One(typed::Rendered {
                value,
                types: &types,
            })
        };
        if paths.len() == 1 {
            return render_with_limit(&value, output_limit, formatting).map(Some);
        }
        object.insert(path.source.as_str(), value);
    }
    render_with_limit(&object, output_limit, formatting).map(Some)
}

struct BoundedDocument {
    bytes: Vec<u8>,
    limit: usize,
}
impl io::Write for BoundedDocument {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(invalid("ERR JSON output exceeds limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn to_bytes<T: serde::Serialize>(value: &T) -> io::Result<Vec<u8>> {
    json_write_bounded(value, MAX_JSON_BYTES)
}

pub fn json_write_bounded<T: serde::Serialize>(value: &T, limit: usize) -> io::Result<Vec<u8>> {
    render_with_limit(value, limit, [b""; 3])
}

fn render_with_limit<T: serde::Serialize>(
    value: &T,
    limit: usize,
    [indent, newline, space]: [&[u8]; 3],
) -> io::Result<Vec<u8>> {
    let mut sink = BoundedDocument {
        bytes: Vec::new(),
        limit,
    };
    serialization::write_formatted(&mut sink, value, indent, newline, space)?;
    Ok(sink.bytes)
}

/// A path operation stages all edits in a private document and publishes once.
pub enum JsonEdit {
    Clear,
    Toggle,
    AppendString(String),
    Append(Vec<Value>),
    Insert(i64, Vec<Value>),
    Pop(i64),
    /// Return the exact popped JSON value for recursive RESP3 expansion.
    PopExpanded(i64),
    /// Expand scalar values and serialize arrays, objects and strings as JSON.
    PopShallow(i64),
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
            Self::Pop(index) | Self::PopExpanded(index) | Self::PopShallow(index) => {
                let Some(items) = node.as_array_mut() else {
                    return Ok(None);
                };
                if items.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let index = relative(*index, items.len()).clamp(0, items.len() as i64 - 1) as usize;
                let value = items.remove(index);
                if matches!(self, Self::PopExpanded(_))
                    || matches!(self, Self::PopShallow(_))
                        && matches!(value, Value::Null | Value::Bool(_) | Value::Number(_))
                {
                    value
                } else {
                    Value::String(String::from_utf8(to_bytes(&value)?).map_err(json_error)?)
                }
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
                struct Count(usize);
                impl io::Write for Count {
                    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                        self.0 = self
                            .0
                            .checked_add(bytes.len())
                            .ok_or_else(|| invalid("ERR JSON document exceeds limit"))?;
                        Ok(bytes.len())
                    }
                    fn flush(&mut self) -> io::Result<()> {
                        Ok(())
                    }
                }
                let mut count = Count(0);
                serde_json::to_writer(&mut count, values).map_err(json_error)?;
                Ok(count.0)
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
        self.json_edit_deferred(key, path, |_| true, || Ok(edit))
    }

    /// Parse an edit only when a selected value has the required type. The
    /// callback runs under the key's write guard and must not re-enter storage.
    /// A missing key or unmatched type therefore keeps its normal reply even
    /// when an otherwise unused numeric/string operand is invalid.
    pub fn json_edit_deferred<E: Borrow<JsonEdit>>(
        &self,
        key: &[u8],
        path: &DocumentPath,
        accepts: impl Fn(&Value) -> bool,
        make: impl FnOnce() -> io::Result<E>,
    ) -> io::Result<Vec<Option<Value>>> {
        self.json_edit_deferred_projected(key, path, accepts, make, Ok)
    }

    /// Project and validate an actual result in the write transaction before
    /// publishing the document. Ordinary callers use the same native edit.
    pub fn json_edit_deferred_projected<E: Borrow<JsonEdit>, R>(
        &self,
        key: &[u8],
        path: &DocumentPath,
        accepts: impl Fn(&Value) -> bool,
        make: impl FnOnce() -> io::Result<E>,
        project: impl FnOnce(Vec<Option<Value>>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.modify_json(key, |raw| {
            let (change, results) = edit_document(raw, path, accepts, make)?;
            Ok((change, project(results)?))
        })
    }

    /// Resolve command options after opening the key for writing, before
    /// inspecting its value. Resolution failures retain write-open observers.
    pub fn json_edit_resolved(
        &self,
        key: &[u8],
        resolve: impl FnOnce() -> io::Result<(DocumentPath, JsonEdit)>,
    ) -> io::Result<(DocumentPath, Vec<Option<Value>>)> {
        self.json_edit_resolved_projected(key, resolve, |path, result| Ok((path, result)))
    }

    /// Project or validate an edit's existing result before publishing the
    /// document. The callback must not re-enter storage.
    pub fn json_edit_resolved_projected<R>(
        &self,
        key: &[u8],
        resolve: impl FnOnce() -> io::Result<(DocumentPath, JsonEdit)>,
        project: impl FnOnce(DocumentPath, Vec<Option<Value>>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.modify_json(key, |raw| {
            let (path, edit) = resolve()?;
            let (change, result) = edit_document(raw, &path, |_| true, || Ok(&edit))?;
            Ok((change, project(path, result)?))
        })
    }
}

type EditedDocument = (Change<Vec<u8>>, Vec<Option<Value>>);

fn edit_document<E: Borrow<JsonEdit>>(
    raw: Option<&[u8]>,
    path: &DocumentPath,
    accepts: impl Fn(&Value) -> bool,
    make: impl FnOnce() -> io::Result<E>,
) -> io::Result<EditedDocument> {
    let raw = raw.ok_or_else(|| {
        invalid("ERR could not perform this operation on a key that doesn't exist")
    })?;
    let mut doc = typed::Document::stored(contents(raw)?)?;
    let targets = path.select_typed(&doc.value, path.steps.len(), &path.types_for(&doc))?;
    if !targets.iter().any(|(_, value)| accepts(value)) {
        return Ok((Change::Keep, vec![None; targets.len()]));
    }
    let edit = make()?;
    let edit = edit.borrow();
    let inserted = edit.inserted_bytes()?.saturating_mul(targets.len());
    if inserted > MAX_JSON_BYTES {
        return Err(invalid("ERR JSON document exceeds limit"));
    }
    let limits = path.mutation_limits();
    if let Some(limits) = limits {
        // Dynamic edits may apply the same operand to many locations. Charge
        // actual fanout before the edit clones that operand.
        if inserted > limits.bytes {
            return Err(crate::resource_limit("value exceeds budget"));
        }
        let structural = matches!(
            edit,
            JsonEdit::Append(_)
                | JsonEdit::Insert(..)
                | JsonEdit::Pop(_)
                | JsonEdit::PopExpanded(_)
                | JsonEdit::PopShallow(_)
                | JsonEdit::Trim(..)
                | JsonEdit::Clear
        );
        let mut work = 0usize;
        for (_, value) in &targets {
            let members = if structural {
                match value {
                    Value::Array(items) => items.len(),
                    Value::Object(fields) => fields.len(),
                    _ => 0,
                }
            } else {
                0
            };
            work = work
                .saturating_add(1 + members)
                .saturating_add(if structural { doc.arrays.len() } else { 0 });
            if work > limits.work {
                return Err(crate::resource_limit("JSON mutation exceeds work budget"));
            }
        }
    }
    let mut targets: Vec<_> = targets
        .into_iter()
        .enumerate()
        .map(|(i, (ptr, _))| (i, ptr))
        .collect();
    let mut output = vec![None; targets.len()];
    targets.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
    let mut changed = false;
    let mut remaining_output = limits.map(|limit| limit.bytes);
    for (i, p) in targets {
        output[i] = doc.edit(&p, edit, remaining_output.as_mut())?;
        changed |= output[i].is_some();
    }
    Ok((
        if changed {
            Change::set(doc.encode_scoped(limits.map(|limit| limit.bytes))?)
        } else {
            Change::Keep
        },
        output,
    ))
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
    fn prepare(
        doc: Option<&typed::Document>,
        path: &DocumentPath,
        mode: JsonSetMode,
    ) -> io::Result<Self> {
        path.addressable()?;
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
        let types = path.types_for(doc);
        let doc = &doc.value;
        if mode == JsonSetMode::Nx && !path.static_path {
            return Err(invalid("ERR wrong static path"));
        }
        let mut targets: Vec<_> = path
            .select_typed(doc, path.steps.len(), &types)?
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
        let parents = path.select_typed(doc, path.steps.len() - 1, &types)?;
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
        doc: &mut Option<typed::Document>,
        value: &typed::Document,
        input_bytes: usize,
        merge: bool,
        limits: Option<SelectionLimits>,
    ) -> io::Result<bool> {
        let mut changed = false;
        match self {
            Self::Skip => (),
            Self::Root => {
                if let Some(existing) = doc
                    && merge
                {
                    existing.merge("", value)?;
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
                if let Some(limits) = limits {
                    if paths.len().saturating_mul(input_bytes) > limits.bytes {
                        return Err(crate::resource_limit("value exceeds budget"));
                    }
                    // Merge and replacement both touch array type metadata.
                    // Charge potential repeated scans before cloning values.
                    let mut nodes = 0usize;
                    fn count_nodes(value: &Value, count: &mut usize, max: usize) -> io::Result<()> {
                        *count = count.saturating_add(1);
                        if *count > max {
                            return Err(crate::resource_limit("JSON mutation exceeds work budget"));
                        }
                        match value {
                            Value::Array(items) => {
                                for item in items {
                                    count_nodes(item, count, max)?;
                                }
                            }
                            Value::Object(fields) => {
                                for item in fields.values() {
                                    count_nodes(item, count, max)?;
                                }
                            }
                            _ => (),
                        }
                        Ok(())
                    }
                    count_nodes(&value.value, &mut nodes, limits.work)?;
                    let per_target = nodes
                        .saturating_add(doc.arrays.len())
                        .saturating_add(value.arrays.len());
                    let work = if merge {
                        // Every patch node can update array metadata or remove
                        // a member. Bound the possible scans of this target.
                        let mut doc_nodes = 0;
                        count_nodes(&doc.value, &mut doc_nodes, limits.work)?;
                        nodes.saturating_mul(doc_nodes.saturating_add(doc.arrays.len()).max(1))
                    } else {
                        per_target
                    };
                    if paths.len().saturating_mul(work) > limits.work {
                        return Err(crate::resource_limit("JSON mutation exceeds work budget"));
                    }
                }
                for ptr in paths {
                    if let Self::Insert { leaf, .. } = self {
                        if let Some(obj) = doc.value.pointer_mut(ptr).and_then(Value::as_object_mut)
                            && !obj.contains_key(leaf)
                        {
                            obj.insert(leaf.clone(), value.value.clone());
                            doc.insert_types(&typed::child(ptr, leaf), value);
                            changed = true;
                        }
                    } else {
                        if doc.value.pointer(ptr).is_none() {
                            continue;
                        }
                        if merge {
                            doc.merge(ptr, value)?;
                        } else {
                            doc.replace_kind(ptr, &value.value)?;
                            *doc.value.pointer_mut(ptr).unwrap() = value.value.clone();
                            doc.insert_types(ptr, value);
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
    mset_changes(
        original,
        ops.iter()
            .map(|(slot, path, input)| (*slot, BatchPath::Parsed(path), *input)),
        |_| {},
        |_| Ok(()),
    )
}

/// Project a JSON.MSET command including write-open observer events. A command
/// error keeps every value while touching only keys opened before that error.
/// Commit the returned edits before exposing the inner command result.
pub fn json_mset_observed_changes(
    original: &[Option<crate::EntryRef<'_, [u8]>>],
    ops: &[(usize, &[u8], &[u8])],
) -> (Vec<crate::TransactionEdit>, io::Result<bool>) {
    json_mset_observed_with_policy(original, ops, |_| Ok(()))
}

/// Apply a caller's path admission to the parsed batch before any edit
/// is applied. This is the same write-open/atomic projection as JSON.MSET.
pub fn json_mset_observed_with_policy(
    original: &[Option<crate::EntryRef<'_, [u8]>>],
    ops: &[(usize, &[u8], &[u8])],
    path_policy: impl Fn(&mut DocumentPath) -> io::Result<()>,
) -> (Vec<crate::TransactionEdit>, io::Result<bool>) {
    let mut opened = vec![false; original.len()];
    let result = mset_changes(
        original,
        ops.iter()
            .map(|(slot, path, input)| (*slot, BatchPath::Raw(path), *input)),
        |slot| opened[slot] = true,
        path_policy,
    );
    let (mut changes, result) = match result {
        Ok((changes, complete)) => (changes, Ok(complete)),
        Err(error) => (
            (0..original.len()).map(|_| Change::Keep.into()).collect(),
            Err(error),
        ),
    };
    for (change, opened) in changes.iter_mut().zip(opened) {
        if opened && matches!(change, crate::TransactionEdit::Value(Change::Keep)) {
            *change = crate::TransactionEdit::Touch;
        }
    }
    (changes, result)
}

enum BatchPath<'a> {
    Parsed(&'a DocumentPath),
    Raw(&'a [u8]),
}

fn mset_changes<'a>(
    original: &[Option<crate::EntryRef<'_, [u8]>>],
    ops: impl ExactSizeIterator<Item = (usize, BatchPath<'a>, &'a [u8])>,
    mut opened: impl FnMut(usize),
    path_policy: impl Fn(&mut DocumentPath) -> io::Result<()>,
) -> io::Result<(Vec<crate::TransactionEdit>, bool)> {
    let mut documents: Vec<Option<typed::Document>> = (0..original.len()).map(|_| None).collect();
    let mut loaded = vec![false; original.len()];
    let mut dirty = vec![false; original.len()];
    let mut output_limits = None;
    let mut actions = Vec::with_capacity(ops.len());
    for (slot, path, input) in ops {
        if slot >= original.len() {
            return Err(invalid("invalid JSON batch slot"));
        }
        opened(slot);
        if !loaded[slot] {
            documents[slot] = original[slot]
                .map(|e| contents(e.value).and_then(typed::Document::stored))
                .transpose()?;
            loaded[slot] = true;
        }
        let mut parsed;
        let path = match path {
            BatchPath::Parsed(path) => path,
            BatchPath::Raw(raw) => {
                std::str::from_utf8(raw)
                    .map_err(|_| json_error("Couldn't parse as UTF-8 string"))?;
                parsed = DocumentPath::parse(raw)?;
                path_policy(&mut parsed)?;
                &parsed
            }
        };
        let plan = SetPlan::prepare(documents[slot].as_ref(), path, JsonSetMode::Set)?;
        std::str::from_utf8(input).map_err(|_| json_error("Couldn't parse as UTF-8 string"))?;
        let value = typed::Document::parse(input, None)?;
        let limits = path.mutation_limits();
        if let Some(limits) = limits {
            output_limits.get_or_insert_with(|| vec![None; original.len()])[slot] =
                Some(limits.bytes);
        }
        actions.push((slot, plan, value, input.len(), limits));
    }
    let mut complete = true;
    for (slot, plan, value, bytes, limits) in actions {
        let changed = plan.apply(&mut documents[slot], &value, bytes, false, limits)?;
        complete &= changed;
        dirty[slot] |= changed;
    }
    let edits = documents
        .into_iter()
        .enumerate()
        .map(|(i, doc)| {
            let change = if dirty[i] {
                Change::Put {
                    value: doc
                        .unwrap()
                        .encode_scoped(output_limits.as_ref().and_then(|limits| limits[i]))?,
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
