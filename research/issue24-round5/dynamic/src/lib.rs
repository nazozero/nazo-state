//! Dynamic native keys, boxed non-Clone payloads and virtual numeric metadata.
//! Arithmetic is 64 independent GF(2) lanes, not GF(2^64).
use std::collections::{BTreeSet, HashMap};
use std::hash::{BuildHasherDefault, DefaultHasher};

type Entries<V> = HashMap<u64, Entry<V>, BuildHasherDefault<DefaultHasher>>;

struct Entry<V> {
    row: usize,
    column: usize,
    residual: u64,
    payload: Box<V>,
}

pub struct View<'a, V> {
    pub row: usize,
    pub column: usize,
    pub value: u64,
    pub payload: &'a V,
}

#[derive(Debug)]
pub struct Stats {
    pub entries: usize,
    pub map_capacity: usize,
    pub entry_bytes: usize,
    pub parity_members: usize,
    pub max_parity_degree: usize,
    pub vector_capacity_bytes: usize,
}

pub trait NativeState<V>: Sized {
    fn new(rows: usize, columns: usize) -> Self;
    /// A duplicate is rejected, returning the supplied unallocated payload.
    fn insert(
        &mut self,
        key: u64,
        row: usize,
        column: usize,
        value: u64,
        payload: V,
    ) -> Result<(), V>;
    fn remove(&mut self, key: u64) -> Option<Box<V>>;
    fn relabel(&mut self, key: u64, row: usize, column: usize) -> bool;
    fn set(&mut self, key: u64, value: u64) -> bool;
    fn get(&self, key: u64) -> Option<View<'_, V>>;
    fn column(&self, column: usize) -> u64;
    fn xor_row(&mut self, row: usize, delta: u64);
    fn stats(&self) -> Stats;
    fn keys(&self) -> Vec<u64>;

    fn feedback(&mut self, row: usize, column: usize, mask: u64, bias: u64) {
        let delta = bias ^ (mask & self.column(column));
        self.xor_row(row, delta);
    }
}

fn toggle(set: &mut BTreeSet<usize>, value: usize) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

/// Conventional row tags with exact logical column sums and actual odd-column
/// membership per row. This already avoids visiting each payload on bulk work.
pub struct Eager<V> {
    entries: Entries<V>,
    tags: Vec<u64>,
    columns: Vec<u64>,
    odd_columns: Vec<BTreeSet<usize>>,
}

impl<V> NativeState<V> for Eager<V> {
    fn new(rows: usize, columns: usize) -> Self {
        assert!(rows > 0 && columns > 0);
        Self {
            entries: Entries::default(),
            tags: vec![0; rows],
            columns: vec![0; columns],
            odd_columns: vec![BTreeSet::new(); rows],
        }
    }

    fn insert(
        &mut self,
        key: u64,
        row: usize,
        column: usize,
        value: u64,
        payload: V,
    ) -> Result<(), V> {
        assert!(row < self.tags.len() && column < self.columns.len());
        match self.entries.entry(key) {
            std::collections::hash_map::Entry::Occupied(_) => Err(payload),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(Entry {
                    row,
                    column,
                    residual: value ^ self.tags[row],
                    payload: Box::new(payload),
                });
                self.columns[column] ^= value;
                toggle(&mut self.odd_columns[row], column);
                Ok(())
            }
        }
    }

    fn remove(&mut self, key: u64) -> Option<Box<V>> {
        let entry = self.entries.remove(&key)?;
        self.columns[entry.column] ^= entry.residual ^ self.tags[entry.row];
        toggle(&mut self.odd_columns[entry.row], entry.column);
        Some(entry.payload)
    }

    fn relabel(&mut self, key: u64, row: usize, column: usize) -> bool {
        assert!(row < self.tags.len() && column < self.columns.len());
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        if entry.row == row && entry.column == column {
            return true;
        }
        let value = entry.residual ^ self.tags[entry.row];
        self.columns[entry.column] ^= value;
        self.columns[column] ^= value;
        toggle(&mut self.odd_columns[entry.row], entry.column);
        toggle(&mut self.odd_columns[row], column);
        entry.residual = value ^ self.tags[row];
        entry.row = row;
        entry.column = column;
        true
    }

    fn set(&mut self, key: u64, value: u64) -> bool {
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        let residual = value ^ self.tags[entry.row];
        self.columns[entry.column] ^= entry.residual ^ residual;
        entry.residual = residual;
        true
    }

    fn get(&self, key: u64) -> Option<View<'_, V>> {
        self.entries.get(&key).map(|entry| View {
            row: entry.row,
            column: entry.column,
            value: entry.residual ^ self.tags[entry.row],
            payload: entry.payload.as_ref(),
        })
    }

    fn column(&self, column: usize) -> u64 {
        self.columns[column]
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
        if delta != 0 {
            for &column in &self.odd_columns[row] {
                self.columns[column] ^= delta;
            }
        }
    }

    fn stats(&self) -> Stats {
        Stats {
            entries: self.entries.len(),
            map_capacity: self.entries.capacity(),
            entry_bytes: size_of::<(u64, Entry<V>)>(),
            parity_members: self.odd_columns.iter().map(BTreeSet::len).sum(),
            max_parity_degree: self
                .odd_columns
                .iter()
                .map(BTreeSet::len)
                .max()
                .unwrap_or(0),
            vector_capacity_bytes: (self.tags.capacity() + self.columns.capacity())
                * size_of::<u64>()
                + self.odd_columns.capacity() * size_of::<BTreeSet<usize>>(),
        }
    }

    fn keys(&self) -> Vec<u64> {
        self.entries.keys().copied().collect()
    }
}

/// H = all-ones + E. E stores only present parity exceptions, by column.
/// The complete key map remains authoritative for ownership and cardinality.
pub struct Factored<V> {
    entries: Entries<V>,
    tags: Vec<u64>,
    residual_columns: Vec<u64>,
    exceptions: Vec<BTreeSet<usize>>,
    image: u64,
}

impl<V> NativeState<V> for Factored<V> {
    fn new(rows: usize, columns: usize) -> Self {
        assert!(rows > 0 && columns > 0);
        // Empty map has H=0, hence E=all-ones. Initializing the complete grid
        // removes these entries. This real construction cost is not hidden.
        let all_rows: BTreeSet<_> = (0..rows).collect();
        Self {
            entries: Entries::default(),
            tags: vec![0; rows],
            residual_columns: vec![0; columns],
            exceptions: vec![all_rows; columns],
            image: 0,
        }
    }

    fn insert(
        &mut self,
        key: u64,
        row: usize,
        column: usize,
        value: u64,
        payload: V,
    ) -> Result<(), V> {
        assert!(row < self.tags.len() && column < self.residual_columns.len());
        match self.entries.entry(key) {
            std::collections::hash_map::Entry::Occupied(_) => Err(payload),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let residual = value ^ self.tags[row];
                entry.insert(Entry {
                    row,
                    column,
                    residual,
                    payload: Box::new(payload),
                });
                self.residual_columns[column] ^= residual;
                toggle(&mut self.exceptions[column], row);
                Ok(())
            }
        }
    }

    fn remove(&mut self, key: u64) -> Option<Box<V>> {
        let entry = self.entries.remove(&key)?;
        self.residual_columns[entry.column] ^= entry.residual;
        toggle(&mut self.exceptions[entry.column], entry.row);
        Some(entry.payload)
    }

    fn relabel(&mut self, key: u64, row: usize, column: usize) -> bool {
        assert!(row < self.tags.len() && column < self.residual_columns.len());
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        if entry.row == row && entry.column == column {
            return true;
        }
        let residual = entry.residual ^ self.tags[entry.row] ^ self.tags[row];
        self.residual_columns[entry.column] ^= entry.residual;
        self.residual_columns[column] ^= residual;
        toggle(&mut self.exceptions[entry.column], entry.row);
        toggle(&mut self.exceptions[column], row);
        entry.row = row;
        entry.column = column;
        entry.residual = residual;
        true
    }

    fn set(&mut self, key: u64, value: u64) -> bool {
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        let residual = value ^ self.tags[entry.row];
        self.residual_columns[entry.column] ^= entry.residual ^ residual;
        entry.residual = residual;
        true
    }

    fn get(&self, key: u64) -> Option<View<'_, V>> {
        self.entries.get(&key).map(|entry| View {
            row: entry.row,
            column: entry.column,
            value: entry.residual ^ self.tags[entry.row],
            payload: entry.payload.as_ref(),
        })
    }

    fn column(&self, column: usize) -> u64 {
        self.exceptions[column]
            .iter()
            .fold(self.residual_columns[column] ^ self.image, |sum, &row| {
                sum ^ self.tags[row]
            })
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
        self.image ^= delta;
    }

    fn stats(&self) -> Stats {
        Stats {
            entries: self.entries.len(),
            map_capacity: self.entries.capacity(),
            entry_bytes: size_of::<(u64, Entry<V>)>(),
            parity_members: self.exceptions.iter().map(BTreeSet::len).sum(),
            max_parity_degree: self.exceptions.iter().map(BTreeSet::len).max().unwrap_or(0),
            vector_capacity_bytes: (self.tags.capacity() + self.residual_columns.capacity())
                * size_of::<u64>()
                + self.exceptions.capacity() * size_of::<BTreeSet<usize>>(),
        }
    }

    fn keys(&self) -> Vec<u64> {
        self.entries.keys().copied().collect()
    }
}

#[derive(Debug)]
pub struct Payload {
    pub id: u64,
}

#[derive(Clone, Copy)]
pub struct Initial {
    pub key: u64,
    pub row: usize,
    pub column: usize,
    pub value: u64,
    pub payload_id: u64,
}

#[derive(Clone, Copy)]
pub enum Mutation {
    Set {
        key: u64,
        value: u64,
    },
    Insert(Initial),
    Remove {
        key: u64,
    },
    Relabel {
        key: u64,
        row: usize,
        column: usize,
    },
    Feedback {
        row: usize,
        column: usize,
        mask: u64,
        bias: u64,
    },
}

#[derive(Clone, Copy)]
pub struct Operation {
    pub mutation: Mutation,
    pub query_key: u64,
    pub query_column: usize,
}

pub fn mix(sum: u64, value: u64) -> u64 {
    sum.rotate_left(7) ^ value.wrapping_add(0x9e37_79b9_7f4a_7c15)
}

impl Operation {
    pub fn apply<S: NativeState<Payload>>(self, state: &mut S) -> u64 {
        let result = match self.mutation {
            Mutation::Set { key, value } => u64::from(state.set(key, value)),
            Mutation::Insert(v) => u64::from(
                state
                    .insert(
                        v.key,
                        v.row,
                        v.column,
                        v.value,
                        Payload { id: v.payload_id },
                    )
                    .is_ok(),
            ),
            Mutation::Remove { key } => state.remove(key).map_or(0, |payload| mix(1, payload.id)),
            Mutation::Relabel { key, row, column } => u64::from(state.relabel(key, row, column)),
            Mutation::Feedback {
                row,
                column,
                mask,
                bias,
            } => {
                state.feedback(row, column, mask, bias);
                1
            }
        };
        let value = state.get(self.query_key).map_or(0, |v| {
            mix(
                mix(mix(mix(1, v.payload.id), v.value), v.row as u64),
                v.column as u64,
            )
        });
        mix(mix(result, value), state.column(self.query_column))
    }
}

pub fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut v = *seed;
    v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    v ^ (v >> 31)
}

pub fn initial(rows: usize, columns: usize, degree: usize, mut seed: u64) -> Vec<Initial> {
    assert!(rows > 0 && columns > 0 && degree <= rows);
    let mut values = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let key = values.len() as u64;
            values.push(Initial {
                key,
                row,
                column,
                value: random(&mut seed),
                payload_id: key,
            });
        }
    }
    for column in 0..columns {
        for shift in 0..degree {
            let key = values.len() as u64;
            values.push(Initial {
                key,
                row: (column + shift) % rows,
                column,
                value: random(&mut seed),
                payload_id: key,
            });
        }
    }
    values
}

pub fn construct<S: NativeState<Payload>>(rows: usize, columns: usize, values: &[Initial]) -> S {
    let mut state = S::new(rows, columns);
    for v in values {
        assert!(
            state
                .insert(
                    v.key,
                    v.row,
                    v.column,
                    v.value,
                    Payload { id: v.payload_id }
                )
                .is_ok()
        );
    }
    state
}

pub fn trace(
    rows: usize,
    columns: usize,
    initial_len: usize,
    count: usize,
    point_percent: u64,
    churn_percent: u64,
    mut seed: u64,
) -> Vec<Operation> {
    assert!(rows > 0 && columns > 0 && point_percent + churn_percent <= 100);
    let pool = (rows * columns / 16).clamp(32, 512);
    let anchors = 64.min(rows * columns);
    let mut present = vec![false; pool];
    let mut out = Vec::with_capacity(count);
    for step in 0..count {
        let choice = random(&mut seed) % 100;
        let mutation = if choice < point_percent {
            Mutation::Set {
                key: random(&mut seed) % (initial_len + pool) as u64,
                value: random(&mut seed),
            }
        } else if choice < point_percent + churn_percent / 2 {
            let slot = random(&mut seed) as usize % pool;
            let key = (initial_len + slot) as u64;
            present[slot] = !present[slot];
            if present[slot] {
                Mutation::Insert(Initial {
                    key,
                    row: random(&mut seed) as usize % rows,
                    column: random(&mut seed) as usize % columns,
                    value: random(&mut seed),
                    payload_id: 0x8000_0000_0000_0000 ^ step as u64,
                })
            } else {
                Mutation::Remove { key }
            }
        } else if choice < point_percent + churn_percent {
            Mutation::Relabel {
                key: ((random(&mut seed) as usize % anchors) * 104729 % (rows * columns)) as u64,
                row: random(&mut seed) as usize % rows,
                column: random(&mut seed) as usize % columns,
            }
        } else {
            Mutation::Feedback {
                row: random(&mut seed) as usize % rows,
                column: random(&mut seed) as usize % columns,
                mask: random(&mut seed),
                bias: random(&mut seed),
            }
        };
        out.push(Operation {
            mutation,
            query_key: random(&mut seed) % (initial_len + pool) as u64,
            query_column: random(&mut seed) as usize % columns,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    // Literal logical metadata and ownership IDs; no row tags or parity cache.
    fn oracle(raw: &mut HashMap<u64, Initial>, op: Operation) -> u64 {
        let result = match op.mutation {
            Mutation::Set { key, value } => raw.get_mut(&key).map_or(0, |v| {
                v.value = value;
                1
            }),
            Mutation::Insert(v) => match raw.entry(v.key) {
                std::collections::hash_map::Entry::Occupied(_) => 0,
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(v);
                    1
                }
            },
            Mutation::Remove { key } => raw.remove(&key).map_or(0, |v| mix(1, v.payload_id)),
            Mutation::Relabel { key, row, column } => raw.get_mut(&key).map_or(0, |v| {
                v.row = row;
                v.column = column;
                1
            }),
            Mutation::Feedback {
                row,
                column,
                mask,
                bias,
            } => {
                let source = raw
                    .values()
                    .filter(|v| v.column == column)
                    .fold(0, |s, v| s ^ v.value);
                let delta = bias ^ (mask & source);
                for v in raw.values_mut().filter(|v| v.row == row) {
                    v.value ^= delta;
                }
                1
            }
        };
        let value = raw.get(&op.query_key).map_or(0, |v| {
            mix(
                mix(mix(mix(1, v.payload_id), v.value), v.row as u64),
                v.column as u64,
            )
        });
        let column = raw
            .values()
            .filter(|v| v.column == op.query_column)
            .fold(0, |s, v| s ^ v.value);
        mix(mix(result, value), column)
    }

    fn check<S: NativeState<Payload>>(state: &S, raw: &HashMap<u64, Initial>, columns: usize) {
        assert_eq!(state.stats().entries, raw.len());
        for v in raw.values() {
            let actual = state.get(v.key).unwrap();
            assert_eq!(
                (actual.row, actual.column, actual.value, actual.payload.id),
                (v.row, v.column, v.value, v.payload_id)
            );
        }
        for column in 0..columns {
            assert_eq!(
                state.column(column),
                raw.values()
                    .filter(|v| v.column == column)
                    .fold(0, |s, v| s ^ v.value)
            );
        }
    }

    #[test]
    fn dynamic_dense_histories_match_literal_key_map() {
        for (rows, columns, degree) in [(1, 1, 0), (2, 3, 1), (4, 4, 1), (5, 7, 3), (8, 8, 8)] {
            let values = initial(rows, columns, degree, 0xabc9_1001);
            let mut raw: HashMap<_, _> = values.iter().map(|v| (v.key, *v)).collect();
            let mut eager: Eager<Payload> = construct(rows, columns, &values);
            let mut factored: Factored<Payload> = construct(rows, columns, &values);
            for (step, op) in trace(rows, columns, values.len(), 2048, 20, 30, 0x27a9_5003)
                .into_iter()
                .enumerate()
            {
                let expected = oracle(&mut raw, op);
                assert_eq!(op.apply(&mut eager), expected);
                assert_eq!(op.apply(&mut factored), expected);
                if step.is_multiple_of(37) {
                    check(&eager, &raw, columns);
                    check(&factored, &raw, columns);
                }
            }
            check(&eager, &raw, columns);
            check(&factored, &raw, columns);
        }
    }

    #[test]
    fn empty_map_cancels_base_and_insert_ignores_past_bulk() {
        let values = initial(4, 4, 1, 13);
        let mut state: Factored<Payload> = construct(4, 4, &values);
        assert_eq!(state.stats().parity_members, 4);
        for row in 0..4 {
            state.xor_row(row, 17 + row as u64);
        }
        for v in &values {
            assert!(state.remove(v.key).is_some());
        }
        assert_eq!(state.stats().entries, 0);
        assert_eq!(state.stats().parity_members, 16);
        for column in 0..4 {
            assert_eq!(state.column(column), 0);
        }
        state.xor_row(2, 123);
        assert!(state.insert(0, 2, 3, 99, Payload { id: 77 }).is_ok());
        assert_eq!(state.get(0).unwrap().value, 99);
        assert_eq!(state.column(3), 99);
        assert!(state.insert(0, 1, 1, 8, Payload { id: 88 }).is_err());
        assert_eq!(state.column(3), 99);
        assert!(!state.relabel(100, 1, 1));
        assert!(!state.set(100, 1));
        assert!(state.remove(100).is_none());
        assert_eq!(state.get(0).unwrap().payload.id, 77);
    }

    #[test]
    fn parity_cancellation_never_deletes_distinct_native_keys() {
        let mut state = Factored::<Payload>::new(1, 1);
        assert!(state.insert(10, 0, 0, 5, Payload { id: 10 }).is_ok());
        assert!(state.insert(20, 0, 0, 6, Payload { id: 20 }).is_ok());
        assert_eq!(state.stats().entries, 2);
        assert_eq!(state.stats().parity_members, 1);
        assert_eq!(state.column(0), 3);
        state.xor_row(0, 11);
        assert_eq!(state.get(10).unwrap().value, 5 ^ 11);
        assert_eq!(state.get(20).unwrap().value, 6 ^ 11);
        assert_eq!(state.column(0), 3);
        drop(state.remove(10).unwrap());
        assert_eq!(state.stats().entries, 1);
        assert_eq!(state.column(0), 6 ^ 11);
        assert_eq!(state.get(20).unwrap().payload.id, 20);
    }

    struct Native {
        id: u64,
        drops: Rc<Cell<usize>>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    fn native_ownership<S: NativeState<Native>>() {
        let drops = Rc::new(Cell::new(0));
        let mut state = S::new(3, 3);
        let object = |id| Native {
            id,
            drops: drops.clone(),
        };
        assert!(state.insert(7, 0, 0, 11, object(7)).is_ok());
        let address = state.get(7).unwrap().payload as *const Native;
        for key in 100..196 {
            assert!(
                state
                    .insert(
                        key,
                        key as usize % 3,
                        (key as usize / 3) % 3,
                        key,
                        object(key)
                    )
                    .is_ok()
            );
        }
        state.xor_row(0, 99);
        let value = state.get(7).unwrap().value;
        assert!(state.relabel(7, 1, 0)); // Same column, different tag.
        assert_eq!(state.get(7).unwrap().value, value);
        assert!(state.relabel(7, 1, 2)); // Same row, different column.
        assert!(state.relabel(7, 1, 2)); // No change.
        assert_eq!(state.get(7).unwrap().payload as *const Native, address);
        assert_eq!(state.get(7).unwrap().payload.id, 7);
        assert!(state.insert(7, 2, 2, 0, object(900)).is_err());
        assert_eq!(drops.get(), 1);
        let removed = state.remove(7).unwrap();
        assert_eq!(&*removed as *const Native, address);
        assert_eq!(drops.get(), 1);
        drop(removed);
        assert_eq!(drops.get(), 2);
        assert!(state.insert(7, 2, 2, 123, object(901)).is_ok());
        assert_eq!(state.get(7).unwrap().value, 123);
        drop(state);
        assert_eq!(drops.get(), 99);
    }

    #[test]
    fn native_addresses_and_exact_drops_survive_churn_and_relabel() {
        native_ownership::<Eager<Native>>();
        native_ownership::<Factored<Native>>();
    }
}
