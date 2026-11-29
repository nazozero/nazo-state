//! Current native incidence in the derivative coordinates of one fixed heap tree.
//! XOR/AND words are 64 independent GF(2) lanes. No dynamic tree selection.
use nazo_state_issue24_dynamic::{Initial, NativeState, Stats, View, random};
use std::collections::{BTreeSet, HashMap};
use std::hash::{BuildHasherDefault, DefaultHasher};

type Entries<V> = HashMap<u64, Entry<V>, BuildHasherDefault<DefaultHasher>>;

struct Entry<V> {
    row: usize,
    column: usize,
    residual: u64,
    payload: Box<V>,
}

fn toggle(set: &mut BTreeSet<usize>, value: usize) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

/// Changing H[column,row] changes its tree derivative at row and its children.
fn incidence(set: &mut BTreeSet<usize>, rows: usize, row: usize) {
    toggle(set, row);
    for child in [2 * row + 1, 2 * row + 2] {
        if child < rows {
            toggle(set, child);
        }
    }
}

pub struct Boundary<V> {
    entries: Entries<V>,
    tags: Vec<u64>,
    residual_columns: Vec<u64>,
    boundaries: Vec<BTreeSet<usize>>,
    subtree_sums: Vec<u64>,
}

impl<V> NativeState<V> for Boundary<V> {
    fn new(rows: usize, columns: usize) -> Self {
        assert!(rows > 0 && columns > 0);
        Self {
            entries: Entries::default(),
            tags: vec![0; rows],
            residual_columns: vec![0; columns],
            boundaries: vec![BTreeSet::new(); columns],
            subtree_sums: vec![0; rows],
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
                incidence(&mut self.boundaries[column], self.tags.len(), row);
                Ok(())
            }
        }
    }

    fn remove(&mut self, key: u64) -> Option<Box<V>> {
        let entry = self.entries.remove(&key)?;
        self.residual_columns[entry.column] ^= entry.residual;
        incidence(
            &mut self.boundaries[entry.column],
            self.tags.len(),
            entry.row,
        );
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
        incidence(
            &mut self.boundaries[entry.column],
            self.tags.len(),
            entry.row,
        );
        incidence(&mut self.boundaries[column], self.tags.len(), row);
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
        self.boundaries[column]
            .iter()
            .fold(self.residual_columns[column], |sum, &row| {
                sum ^ self.subtree_sums[row]
            })
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
        let mut node = row;
        loop {
            self.subtree_sums[node] ^= delta;
            if node == 0 {
                break;
            }
            node = (node - 1) / 2;
        }
    }

    fn stats(&self) -> Stats {
        Stats {
            entries: self.entries.len(),
            map_capacity: self.entries.capacity(),
            entry_bytes: size_of::<(u64, Entry<V>)>(),
            parity_members: self.boundaries.iter().map(BTreeSet::len).sum(),
            max_parity_degree: self.boundaries.iter().map(BTreeSet::len).max().unwrap_or(0),
            vector_capacity_bytes: (self.tags.capacity()
                + self.residual_columns.capacity()
                + self.subtree_sums.capacity())
                * size_of::<u64>()
                + self.boundaries.capacity() * size_of::<BTreeSet<usize>>(),
        }
    }

    fn keys(&self) -> Vec<u64> {
        self.entries.keys().copied().collect()
    }
}

fn in_subtree(mut row: usize, root: usize) -> bool {
    loop {
        if row == root {
            return true;
        }
        if row == 0 {
            return false;
        }
        row = (row - 1) / 2;
    }
}

/// Every family keeps one native record at every cell. A second record changes
/// its parity while retaining a dense map and arbitrary numeric payload metadata.
pub fn initial(
    rows: usize,
    columns: usize,
    family: &str,
    parameter: usize,
    mut seed: u64,
) -> Vec<Initial> {
    assert!(rows > 0 && columns > 0);
    match family {
        "grid" | "interval" => assert!(parameter <= rows),
        "subtree" => assert!(parameter < rows),
        "irregular" => assert!(parameter <= 100),
        _ => panic!("unknown incidence family"),
    }
    if family == "grid" {
        return nazo_state_issue24_dynamic::initial(rows, columns, parameter, seed);
    }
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
        for row in 0..rows {
            let odd = match family {
                "interval" => (row + rows - column % rows) % rows < parameter,
                "subtree" => in_subtree(row, parameter),
                "irregular" => random(&mut seed) % 100 < parameter as u64,
                _ => unreachable!(),
            };
            if !odd {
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
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazo_state_issue24_dynamic::{Mutation, Operation, Payload, construct, mix, trace};
    use std::cell::Cell;
    use std::rc::Rc;

    // Independent literal values: no virtual tags, control sums or derivatives.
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

    fn check(state: &Boundary<Payload>, raw: &HashMap<u64, Initial>, columns: usize) {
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
        // Reconstruct actual incidence from exact keys, then compute adjacent
        // tree-parent differences directly, independent of incremental toggles.
        let mut h = vec![vec![false; state.tags.len()]; columns];
        for v in raw.values() {
            h[v.column][v.row] ^= true;
        }
        for (column, incidence) in h.iter().enumerate() {
            let expected: BTreeSet<_> = (0..incidence.len())
                .filter(|&row| incidence[row] ^ (row > 0 && incidence[(row - 1) / 2]))
                .collect();
            assert_eq!(state.boundaries[column], expected);
        }
    }

    #[test]
    fn mixed_shapes_and_churn_match_literal_native_map() {
        for (rows, columns, family, parameter) in [
            (1, 1, "grid", 0),
            (2, 3, "grid", 2),
            (7, 5, "subtree", 1),
            (8, 7, "interval", 4),
            (9, 6, "irregular", 50),
        ] {
            let values = initial(rows, columns, family, parameter, 0x6a25_19f3);
            let mut raw: HashMap<_, _> = values.iter().map(|v| (v.key, *v)).collect();
            let mut state: Boundary<Payload> = construct(rows, columns, &values);
            for (step, op) in trace(rows, columns, values.len(), 2048, 20, 40, 0x75c1_a239)
                .into_iter()
                .enumerate()
            {
                assert_eq!(op.apply(&mut state), oracle(&mut raw, op));
                if step.is_multiple_of(37) {
                    check(&state, &raw, columns);
                }
            }
            check(&state, &raw, columns);
        }
    }

    #[test]
    fn constant_zero_and_subtree_incidence_have_exact_boundary_counts() {
        for (family, parameter, expected) in [("grid", 0, 3), ("grid", 8, 0), ("subtree", 1, 3)] {
            let values = initial(8, 3, family, parameter, 71);
            let mut raw: HashMap<_, _> = values.iter().map(|v| (v.key, *v)).collect();
            let mut state: Boundary<Payload> = construct(8, 3, &values);
            assert_eq!(state.stats().parity_members, expected);
            for row in 0..8 {
                let op = Operation {
                    mutation: Mutation::Feedback {
                        row,
                        column: row % 3,
                        mask: u64::MAX,
                        bias: 17 + row as u64,
                    },
                    query_key: row as u64,
                    query_column: row % 3,
                };
                assert_eq!(op.apply(&mut state), oracle(&mut raw, op));
            }
            check(&state, &raw, 3);
            for v in values {
                assert!(state.remove(v.key).is_some());
            }
            assert_eq!(state.stats().parity_members, 0);
            for column in 0..3 {
                assert_eq!(state.column(column), 0);
            }
            assert!(state.insert(99, 7, 2, 123, Payload { id: 91 }).is_ok());
            assert_eq!(state.get(99).unwrap().value, 123);
            assert_eq!(state.column(2), 123);
            assert!(state.insert(99, 0, 0, 9, Payload { id: 2 }).is_err());
            assert!(!state.relabel(404, 0, 0));
            assert!(!state.set(404, 0));
            assert!(state.remove(404).is_none());
            assert_eq!(state.column(2), 123);
        }
    }

    #[test]
    fn non_clone_payload_addresses_and_exact_drops() {
        struct Native {
            id: u64,
            drops: Rc<Cell<usize>>,
        }
        impl Drop for Native {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let object = |id| Native {
            id,
            drops: drops.clone(),
        };
        let mut state = Boundary::new(7, 3);
        assert!(state.insert(7, 0, 0, 11, object(7)).is_ok());
        let address = state.get(7).unwrap().payload as *const Native;
        for key in 100..196 {
            assert!(
                state
                    .insert(key, key as usize % 7, key as usize % 3, key, object(key))
                    .is_ok()
            );
        }
        state.xor_row(0, 99);
        let value = state.get(7).unwrap().value;
        assert!(state.relabel(7, 1, 0));
        assert!(state.relabel(7, 1, 2));
        assert!(state.relabel(7, 1, 2));
        assert_eq!(state.get(7).unwrap().value, value);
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
}
