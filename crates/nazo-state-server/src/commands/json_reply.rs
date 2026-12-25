//! Bounded native document projections for script replies. Ordinary JSON
//! commands retain their streaming renderers; the Lua sink borrows the same
//! selected native values and takes ownership only across the Function VM.
use super::ReplyLimits;
use crate::engine::{JsonDocumentItem, JsonDocumentLayout, JsonDocumentPage};
use nazo_state::native::JsonSelection;
use serde_json::Value;
use std::io;

fn error() -> io::Error {
    super::invalid("ERR command reply exceeds budget")
}
pub(super) struct Budget {
    limits: ReplyLimits,
    items: usize,
    bytes: usize,
}
impl Budget {
    pub(super) fn new(limits: ReplyLimits) -> Self {
        Self {
            limits,
            items: 0,
            bytes: 0,
        }
    }
    fn charge(&mut self, bytes: usize, level: usize) -> io::Result<()> {
        if level > 16 || self.items >= self.limits.nodes {
            return Err(error());
        }
        self.items += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.limits.frame_bytes {
            Err(error())
        } else {
            Ok(())
        }
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
    fn remaining(&self) -> usize {
        self.limits
            .frame_bytes
            .saturating_sub(self.bytes + 32)
            .min(self.limits.value_bytes)
    }
    pub(super) fn container(&mut self, level: usize) -> io::Result<()> {
        self.charge(32, level)
    }
    fn rendered(
        &mut self,
        value: &JsonSelection<'_>,
        [indent, newline, space]: [&[u8]; 3],
        level: usize,
    ) -> io::Result<Vec<u8>> {
        if level > 16 || self.items >= self.limits.nodes {
            return Err(error());
        }
        let mut sink = TextBuffer {
            bytes: Vec::new(),
            limit: self.remaining(),
        };
        value.write_formatted(&mut sink, indent, newline, space)?;
        self.text(&sink.bytes, level)?;
        Ok(sink.bytes)
    }

    fn text(&mut self, bytes: &[u8], level: usize) -> io::Result<()> {
        if bytes.len() > self.limits.value_bytes {
            return Err(error());
        }
        self.charge(bytes.len() + 32, level)
    }

    pub(super) fn value(
        &mut self,
        value: &Value,
        structured: bool,
        markers: bool,
        level: usize,
    ) -> io::Result<()> {
        match value {
            Value::String(text) => self.text(text.as_bytes(), level),
            Value::Array(values) if structured => {
                self.container(level)?;
                if markers {
                    self.charge(4, level + 1)?;
                }
                for value in values {
                    self.value(value, structured, markers, level + 1)?;
                }
                Ok(())
            }
            Value::Object(values) if structured => {
                self.container(level)?;
                if markers {
                    self.charge(4, level + 1)?;
                }
                for (key, value) in values {
                    self.text(key.as_bytes(), level + 1)?;
                    self.value(value, structured, markers, level + 1)?;
                }
                Ok(())
            }
            Value::Number(_) => self.charge(64, level),
            _ => self.charge(8, level),
        }
    }
}

struct TextBuffer {
    bytes: Vec<u8>,
    limit: usize,
}

impl io::Write for TextBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(super::invalid("ERR JSON output exceeds limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn project<'a>(
    selections: &[Vec<JsonSelection<'a>>],
    layout: JsonDocumentLayout,
    shallow: Option<[&[u8]; 3]>,
    limits: ReplyLimits,
) -> io::Result<JsonDocumentPage<'a>> {
    let mut budget = Budget::new(limits);
    let outer = usize::from(matches!(layout, JsonDocumentLayout::Expand));
    let array = !matches!(layout, JsonDocumentLayout::Resp { array: false });
    let markers = matches!(layout, JsonDocumentLayout::Resp { .. });
    if outer != 0 {
        budget.container(0)?;
    }
    let mut groups = smallvec::SmallVec::new();
    for values in selections {
        if array {
            budget.container(outer)?;
        }
        let level = outer + usize::from(array);
        let mut group = smallvec::SmallVec::new();
        if !array && values.is_empty() {
            return Err(super::invalid("ERR Path does not exist"));
        }
        for value in values.iter().take(if array { usize::MAX } else { 1 }) {
            if let Some([indent, newline, space]) = shallow
                && matches!(
                    &**value,
                    Value::String(_) | Value::Array(_) | Value::Object(_)
                )
            {
                group.push(JsonDocumentItem::Text(budget.rendered(
                    value,
                    [indent, newline, space],
                    level,
                )?));
            } else {
                budget.value(value, true, markers, level)?;
                group.push(JsonDocumentItem::Borrowed(value.value()));
            }
        }
        groups.push(group);
    }
    Ok(JsonDocumentPage {
        groups,
        layout,
        wire_bound: budget.bytes(),
    })
}
