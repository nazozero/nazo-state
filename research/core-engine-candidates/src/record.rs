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

#[cfg(feature = "packed-cells")]
#[derive(Clone)]
pub(crate) enum Record {
    // end's high bit denotes an eight-byte deadline following the payload.
    Inline { split: u8, end: u8, data: [u8; 21] },
    External(Arc<(Value, Row)>),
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
    pub(crate) fn new(key: &[u8], row: Row) -> Self {
        Self::inline(key, row.value.bytes(), row.deadline)
            .unwrap_or_else(|| Self::External(Arc::new((Value::from_slice(key), row))))
    }
    pub(crate) fn key(&self) -> &[u8] {
        match self {
            Self::Inline { split, data, .. } => &data[..*split as usize],
            Self::External(pair) => pair.0.bytes(),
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
        }
    }
    pub(crate) fn replace(&mut self, row: Row) -> Option<Row> {
        if let Some(compact) = Self::inline(self.key(), row.value.bytes(), row.deadline) {
            let old = std::mem::replace(self, compact);
            return match old {
                Self::Inline { .. } => None,
                Self::External(pair) => Arc::try_unwrap(pair).ok().map(|p| p.1),
            };
        }
        match self {
            Self::External(pair) => Some(std::mem::replace(&mut Arc::make_mut(pair).1, row)),
            Self::Inline { .. } => {
                *self = Self::External(Arc::new((Value::from_slice(self.key()), row)));
                None
            }
        }
    }
    pub(crate) fn retire(self) -> Row {
        match self {
            Self::External(pair) => Arc::unwrap_or_clone(pair).1,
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
