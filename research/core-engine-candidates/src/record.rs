use crate::{
    Entry,
    index::{Row, Value},
};
#[cfg(feature = "packed-cells")]
use std::sync::Arc;
#[cfg(not(feature = "packed-cells"))]
#[derive(Clone)]
pub(crate) struct Record {
    key: Value,
    row: Row,
}
#[cfg(not(feature = "packed-cells"))]
impl Record {
    pub(crate) fn new(key: &[u8], row: Row) -> Self {
        Self {
            key: Value::from_slice(key),
            row,
        }
    }
    pub(crate) fn key(&self) -> &[u8] {
        self.key.bytes()
    }
    pub(crate) fn view(&self) -> Entry<'_> {
        self.row.view()
    }
    pub(crate) fn replace(&mut self, row: Row) -> Option<Row> {
        Some(std::mem::replace(&mut self.row, row))
    }
    pub(crate) fn retire(self) -> Row {
        self.row
    }
    pub(crate) fn set_deadline(&mut self, d: u64) {
        self.row.deadline = d;
    }
    pub(crate) fn patch(&mut self, offset: usize, v: &[u8]) -> bool {
        self.row.value.patch(offset, v)
    }
}

#[cfg(feature = "extent-cells")]
mod extent;
#[cfg(feature = "packed-cells")]
pub(crate) enum Input<'a> {
    Ready(Value),
    #[allow(dead_code)]
    Borrowed(&'a [u8]),
    #[allow(dead_code)]
    Owned(Vec<u8>),
}
#[cfg(feature = "packed-cells")]
impl Input<'_> {
    #[cfg(feature = "extent-cells")]
    pub(crate) fn prepare(self, key: &[u8]) -> Self {
        if extent::fits(key.len(), self.bytes().len()) {
            self
        } else {
            Self::Ready(self.into_value())
        }
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        match self {
            Self::Ready(v) => v.bytes(),
            Self::Borrowed(v) => v,
            Self::Owned(v) => v,
        }
    }
    fn into_value(self) -> Value {
        match self {
            Self::Ready(v) => v,
            Self::Borrowed(v) => Value::from_slice(v),
            Self::Owned(v) => Value::from_vec(v),
        }
    }
}

#[cfg(feature = "packed-cells")]
#[derive(Clone)]
pub(crate) enum Record {
    // end's high bit denotes an eight-byte deadline following the payload.
    Inline {
        split: u8,
        end: u8,
        data: [u8; 21],
    },
    External(Arc<(Value, Row)>),
    #[cfg(feature = "extent-cells")]
    Extent {
        data: Arc<[u8]>,
        // End of the key and the presence bit for the allocation's deadline.
        split: u16,
    },
}
#[cfg(feature = "packed-cells")]
impl Record {
    fn inline(key: &[u8], value: &[u8], deadline: u64) -> Option<Self> {
        let end = key.len().checked_add(value.len())?;
        let cap = if deadline == 0 { 21 } else { 13 };
        if end > cap {
            return None;
        }
        let mut data = [0; 21];
        data[..key.len()].copy_from_slice(key);
        data[key.len()..end].copy_from_slice(value);
        let mut header = end as u8;
        if deadline != 0 {
            data[end..end + 8].copy_from_slice(&deadline.to_le_bytes());
            header |= 128;
        }
        Some(Self::Inline {
            split: key.len() as u8,
            end: header,
            data,
        })
    }
    fn compact(key: &[u8], value: &[u8], deadline: u64) -> Option<Self> {
        let inline = Self::inline(key, value, deadline);
        #[cfg(feature = "extent-cells")]
        if inline.is_none() {
            return extent::pack(key, value, deadline);
        }
        inline
    }
    pub(crate) fn from_input(key: &[u8], input: Input<'_>, deadline: u64) -> Self {
        Self::compact(key, input.bytes(), deadline).unwrap_or_else(|| {
            Self::External(Arc::new((
                Value::from_slice(key),
                Row {
                    value: input.into_value(),
                    deadline,
                },
            )))
        })
    }
    pub(crate) fn new(key: &[u8], row: Row) -> Self {
        Self::from_input(key, Input::Ready(row.value), row.deadline)
    }
    pub(crate) fn key(&self) -> &[u8] {
        match self {
            Self::Inline { split, data, .. } => &data[..*split as usize],
            Self::External(pair) => pair.0.bytes(),
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => extent::key(data, *split),
        }
    }
    pub(crate) fn view(&self) -> Entry<'_> {
        match self {
            Self::Inline { split, end, data } => {
                let n = (end & 127) as usize;
                let deadline = if end & 128 == 0 {
                    0
                } else {
                    u64::from_le_bytes(data[n..n + 8].try_into().unwrap())
                };
                Entry {
                    value: &data[*split as usize..n],
                    deadline,
                }
            }
            Self::External(pair) => pair.1.view(),
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => extent::view(data, *split),
        }
    }
    fn retire_replaced(self) -> Option<Row> {
        match self {
            Self::Inline { .. } => None,
            Self::External(pair) => Arc::try_unwrap(pair).ok().map(|p| p.1),
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => Some(extent::retire(data, split, false)),
        }
    }
    pub(crate) fn replace_input(&mut self, input: Input<'_>, deadline: u64) -> Option<Row> {
        if let Some(inline) = Self::inline(self.key(), input.bytes(), deadline) {
            return std::mem::replace(self, inline).retire_replaced();
        }
        #[cfg(feature = "extent-cells")]
        {
            if let Self::Extent { data, split } = self
                && extent::overwrite(data, split, input.bytes(), deadline)
            {
                return None;
            }
            if let Some(record) = extent::pack(self.key(), input.bytes(), deadline) {
                return std::mem::replace(self, record).retire_replaced();
            }
        }
        let row = Row {
            value: input.into_value(),
            deadline,
        };
        if let Self::External(pair) = self {
            return Some(std::mem::replace(&mut Arc::make_mut(pair).1, row));
        }
        let external = Self::External(Arc::new((Value::from_slice(self.key()), row)));
        std::mem::replace(self, external).retire_replaced()
    }
    #[cfg(not(feature = "flat-cells"))]
    pub(crate) fn replace(&mut self, row: Row) -> Option<Row> {
        self.replace_input(Input::Ready(row.value), row.deadline)
    }
    pub(crate) fn retire(self) -> Row {
        match self {
            Self::External(pair) => Arc::unwrap_or_clone(pair).1,
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => extent::retire(data, split, true),
            inline => {
                let v = inline.view();
                Row {
                    value: Value::from_slice(v.value),
                    deadline: v.deadline,
                }
            }
        }
    }
    pub(crate) fn set_deadline(&mut self, d: u64) {
        if let Some(inline) = Self::inline(self.key(), self.view().value, d) {
            *self = inline;
            return;
        }
        match self {
            Self::External(pair) => Arc::make_mut(pair).1.deadline = d,
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => extent::set_deadline(data, split, d),
            Self::Inline { .. } => {
                let row = Row {
                    value: Value::from_slice(self.view().value),
                    deadline: d,
                };
                *self = Self::new(self.key(), row);
            }
        }
    }
    pub(crate) fn patch(&mut self, offset: usize, v: &[u8]) -> bool {
        match self {
            Self::External(pair) => Arc::make_mut(pair).1.value.patch(offset, v),
            #[cfg(feature = "extent-cells")]
            Self::Extent { data, split } => extent::patch(data, *split, offset, v),
            Self::Inline { data, split, end } => {
                let n = (*end & 127) as usize - *split as usize;
                if offset > n || v.len() > n - offset {
                    return false;
                }
                let at = *split as usize + offset;
                data[at..at + v.len()].copy_from_slice(v);
                true
            }
        }
    }
}
