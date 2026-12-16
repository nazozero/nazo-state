use super::super::{
    Change, Native, NativeBackend, WriteIntent, invalid, ordered, value_type, wrong_type,
};
use std::{io, ops::Range};

/// A prepared positional hash layout. Sorting and duplicate checks happen once.
/// Each import borrows the stored names while writing the replacement value.
pub struct HashFieldset {
    names: Vec<u8>,
    spans: Vec<Range<usize>>,
    order: Vec<usize>,
}

impl HashFieldset {
    pub fn prepare(fields: &[&[u8]]) -> io::Result<Self> {
        if fields.is_empty() {
            return Err(invalid("HIMPORT PREPARE requires at least one field"));
        }
        let mut order: Vec<_> = (0..fields.len()).collect();
        order.sort_unstable_by_key(|&index| fields[index]);
        if order
            .windows(2)
            .any(|pair| fields[pair[0]] == fields[pair[1]])
        {
            return Err(invalid("duplicate field name in fieldset"));
        }
        let mut names = Vec::new();
        let mut spans = Vec::with_capacity(fields.len());
        for field in fields {
            let start = names.len();
            names.extend_from_slice(field);
            spans.push(start..names.len());
        }
        Ok(Self {
            names,
            spans,
            order,
        })
    }

    fn encode(&self, values: &[&[u8]]) -> io::Result<Change<Vec<u8>>> {
        if values.len() != self.spans.len() {
            return Err(invalid("value count does not match fieldset field count"));
        }
        let payload = values
            .iter()
            .try_fold(self.names.len(), |size, value| {
                size.checked_add(value.len())
                    .and_then(|size| size.checked_add(8))
            })
            .ok_or_else(|| invalid("hash is too large"))?;
        let mut writer = ordered::Writer::new(super::HASH, values.len(), payload)?;
        for &index in &self.order {
            writer.push([&self.names[self.spans[index].clone()], values[index]])?;
        }
        Ok(writer.finish())
    }
}

impl<B: NativeBackend> Native<B> {
    /// Replace a hash from a prepared layout, clearing key and field deadlines.
    /// A missing layout is checked after the existing key's type, as in HIMPORT.
    pub fn himport(
        &self,
        key: &[u8],
        fieldset: Option<&HashFieldset>,
        values: &[&[u8]],
    ) -> io::Result<()> {
        self.0
            .native_indexed_update(key, WriteIntent::All, |entry| {
                let change = (|| {
                    if let Some(entry) = entry
                        && value_type(entry.value)? != "hash"
                    {
                        return Err(wrong_type());
                    }
                    fieldset
                        .ok_or_else(|| invalid("no such fieldset"))?
                        .encode(values)
                })();
                match change {
                    Ok(change) => (change, Ok(())),
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
    }
}
