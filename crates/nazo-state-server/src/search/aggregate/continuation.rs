//! Suspended row-local processors after the last materializing stage.
use super::{Budget, Expr, Row, Schema, Step, Value, Values, charge, invalid, projected};
use crate::commands::CommandBudget as _;
use crate::engine::Engine;
use nazo_state::{DatabaseId, native::search::SearchIndex};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
};

struct SavedRow {
    values: Values,
    visible: Vec<Vec<u8>>,
    sequence: Option<u64>,
}
impl SavedRow {
    fn get(&self, name: &[u8]) -> Option<&Value<'static>> {
        self.values
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }
    fn insert(&mut self, name: &[u8], value: Value<'static>) {
        if let Some((_, old)) = self.values.iter_mut().find(|(key, _)| key == name) {
            *old = value;
        } else {
            self.values.push((name.to_vec(), value));
        }
        if !self.visible.iter().any(|key| key == name) {
            self.visible.push(name.to_vec());
        }
    }
    fn size(&self) -> usize {
        self.values.capacity() * std::mem::size_of::<(Vec<u8>, Value<'static>)>()
            + self
                .values
                .iter()
                .map(|(name, value)| name.capacity() + value.size())
                .sum::<usize>()
            + self.visible.capacity() * std::mem::size_of::<Vec<u8>>()
            + self.visible.iter().map(Vec::capacity).sum::<usize>()
    }
    fn finish(mut self) -> Values {
        self.visible
            .into_iter()
            .filter_map(|name| {
                let position = self.values.iter().position(|(key, _)| key == &name)?;
                Some((name, self.values.swap_remove(position).1))
            })
            .collect()
    }
}
enum FieldSource {
    Existing(Vec<u8>),
    Document(Vec<u8>),
}
struct Field {
    source: FieldSource,
    alias: Vec<u8>,
}
enum Operation {
    Load(Vec<Field>),
    LoadAll,
    Apply(Expr, Vec<u8>, Vec<Vec<u8>>),
    Filter(Expr, Vec<Vec<u8>>),
    Limit { skip: usize, remaining: usize },
}

pub(in crate::search) struct Continuation {
    rows: VecDeque<SavedRow>,
    steps: Vec<Operation>,
    schema: Schema,
    root: bool,
    total: usize,
    dialect: u8,
    bytes: usize,
}
impl Continuation {
    pub(super) fn new(
        rows: Vec<Row<'_>>,
        schema: &Schema,
        steps: Vec<Step<'_>>,
        mut available: BTreeSet<Vec<u8>>,
        mut loaded: BTreeSet<Vec<u8>>,
        total: Option<usize>,
        dialect: u8,
    ) -> io::Result<Self> {
        let mut operations = Vec::with_capacity(steps.len());
        let mut program_bytes = 0usize;
        for step in steps {
            let operation = match step {
                Step::Apply(expr, name) => {
                    expr.validate(&available)?;
                    available.insert(name.to_vec());
                    loaded.insert(name.to_vec());
                    let properties = expr.properties();
                    program_bytes += expr.size()
                        + name.len()
                        + properties.iter().map(|p| p.len() + 24).sum::<usize>();
                    Operation::Apply(expr, name.to_vec(), properties)
                }
                Step::Filter(expr) => {
                    expr.validate(&available)?;
                    let properties = expr.properties();
                    program_bytes +=
                        expr.size() + properties.iter().map(|p| p.len() + 24).sum::<usize>();
                    Operation::Filter(expr, properties)
                }
                Step::Limit(skip, remaining) => Operation::Limit { skip, remaining },
                Step::LoadAll => {
                    // LOAD * also permits later expressions over schema keys.
                    available.extend(schema.fields.iter().map(|field| field.name.clone()));
                    loaded.extend(available.iter().cloned());
                    Operation::LoadAll
                }
                Step::Load(fields) => {
                    let mut loads = Vec::with_capacity(fields.len());
                    for (source, alias) in fields {
                        let source = if loaded.contains(alias) {
                            FieldSource::Existing(alias.to_vec())
                        } else if super::query::sortable_value(schema, source) {
                            FieldSource::Existing(source.to_vec())
                        } else {
                            FieldSource::Document(source.to_vec())
                        };
                        let source_size = match &source {
                            FieldSource::Existing(name) | FieldSource::Document(name) => name.len(),
                        };
                        program_bytes += std::mem::size_of::<Field>() + source_size + alias.len();
                        loads.push(Field {
                            source,
                            alias: alias.to_vec(),
                        });
                        available.insert(alias.to_vec());
                        loaded.insert(alias.to_vec());
                    }
                    Operation::Load(loads)
                }
                Step::Group(_, _) | Step::Sort(_, _) => {
                    return Err(invalid("ERR materializing stage in cursor continuation"));
                }
            };
            operations.push(operation);
        }
        let rows: VecDeque<_> = rows
            .into_iter()
            .map(|row| SavedRow {
                values: row
                    .values
                    .into_iter()
                    .map(|(key, value)| (key, value.into_owned()))
                    .collect(),
                visible: row.visible,
                sequence: row.source.hit().map(|source| source.sequence),
            })
            .collect();
        // Projection needs only source kind and field definitions; do not copy
        // vector training models, synonym tables or unrelated catalog state.
        let schema = Schema {
            options: Default::default(),
            identity: Vec::new(),
            incarnation: 0,
            language: String::new(),
            stopwords: Vec::new(),
            models: BTreeMap::new(),
            synonyms: Vec::new(),
            source: schema.source,
            prefixes: Vec::new(),
            fields: schema.fields.clone(),
        };
        let schema_bytes = schema.fields.capacity()
            * std::mem::size_of::<nazo_state::native::search::Field>()
            + schema
                .fields
                .iter()
                .map(|field| field.name.capacity() + field.source.capacity())
                .sum::<usize>();
        let bytes = rows.iter().map(SavedRow::size).sum::<usize>()
            + rows.capacity() * std::mem::size_of::<SavedRow>()
            + operations.capacity() * std::mem::size_of::<Operation>()
            + program_bytes
            + schema_bytes;
        Ok(Self {
            rows,
            steps: operations,
            schema,
            root: total.is_none(),
            total: total.unwrap_or(0),
            dialect,
            bytes,
        })
    }

    pub(in crate::search) fn size(&self) -> usize {
        self.bytes
    }

    pub(in crate::search) fn read(
        &mut self,
        db: &impl Engine,
        id: DatabaseId,
        index: &SearchIndex,
        count: usize,
        budget: crate::commands::ExecutionBudget,
    ) -> io::Result<(Vec<Values>, usize, bool)> {
        let mut total = std::mem::take(&mut self.total);
        let mut result = Vec::new();
        let mut charged = Budget::new(budget.aggregation_bytes());
        let mut visited = 0usize;
        let mut exhausted = false;
        'rows: while result.len() < count {
            visited += 1;
            if budget
                .collection_work()
                .is_some_and(|limit| visited.saturating_mul(self.steps.len().max(1)) > limit)
            {
                return Err(invalid("ERR script aggregation cursor exceeds work budget"));
            }
            if self
                .steps
                .iter()
                .any(|step| matches!(step, Operation::Limit { remaining: 0, .. }))
            {
                exhausted = true;
                break;
            }
            let Some(mut row) = self.rows.pop_front() else {
                exhausted = true;
                break;
            };
            self.bytes -= row.size();
            let hit = row
                .sequence
                .and_then(|sequence| index.document_by_sequence(sequence));
            if self.root {
                if row.sequence.is_some() && hit.is_none() {
                    continue;
                }
                total += 1;
            }
            for step in &mut self.steps {
                match step {
                    Operation::Apply(expr, name, properties) => {
                        for property in properties.iter() {
                            if !row.visible.contains(property) {
                                row.visible.push(property.clone());
                            }
                        }
                        let value = expr
                            .evaluate(&|key| row.get(key).map(Value::borrowed))?
                            .into_owned();
                        charge(&mut charged, name.len() * 2 + value.size() + 96)?;
                        row.insert(name, value);
                    }
                    Operation::Filter(expr, properties) => {
                        for property in properties.iter() {
                            if !row.visible.contains(property) {
                                row.visible.push(property.clone());
                            }
                        }
                        if !expr
                            .evaluate(&|key| row.get(key).map(Value::borrowed))?
                            .truth()
                        {
                            total = total.saturating_sub(1);
                            continue 'rows;
                        }
                    }
                    Operation::Limit { skip, remaining } => {
                        if *skip > 0 {
                            *skip -= 1;
                            continue 'rows;
                        }
                        *remaining -= 1;
                    }
                    Operation::Load(fields) => {
                        let needs_document = fields
                            .iter()
                            .any(|field| matches!(field.source, FieldSource::Document(_)));
                        let content = if needs_document && row.sequence.is_some() {
                            let Some(hit) = hit.as_ref() else {
                                total = total.saturating_sub(1);
                                continue 'rows;
                            };
                            let Some(content) =
                                crate::search::loader::load(db, id, self.schema.source, hit)?
                            else {
                                total = total.saturating_sub(1);
                                continue 'rows;
                            };
                            Some(content)
                        } else {
                            None
                        };
                        for field in fields {
                            let value = match &field.source {
                                FieldSource::Existing(name) => {
                                    row.get(name).cloned().map(super::loaded)
                                }
                                FieldSource::Document(name) => {
                                    if let (Some(hit), Some(content)) =
                                        (hit.as_ref(), content.as_ref())
                                    {
                                        projected(
                                            &hit.with_fields(content),
                                            &self.schema,
                                            name,
                                            self.dialect,
                                            false,
                                        )?
                                        .map(Value::into_owned)
                                    } else {
                                        row.get(name).cloned().map(super::loaded)
                                    }
                                }
                            };
                            if let Some(value) = value {
                                charge(&mut charged, field.alias.len() * 2 + value.size() + 96)?;
                                row.insert(&field.alias, value);
                            }
                        }
                    }
                    Operation::LoadAll => {
                        if row.sequence.is_some() {
                            let Some(hit) = hit.as_ref() else {
                                total = total.saturating_sub(1);
                                continue 'rows;
                            };
                            let Some(content) =
                                crate::search::loader::load(db, id, self.schema.source, hit)?
                            else {
                                total = total.saturating_sub(1);
                                continue 'rows;
                            };
                            let current = hit.with_fields(&content);
                            for (name, raw) in content.iter()? {
                                let value =
                                    projected(&current, &self.schema, name, self.dialect, false)?
                                        .map(Value::into_owned)
                                        .unwrap_or_else(|| {
                                            Value::Bytes(std::borrow::Cow::Owned(raw.to_vec()))
                                        });
                                charge(&mut charged, name.len() * 2 + value.size() + 96)?;
                                row.insert(name, value);
                            }
                        }
                    }
                }
            }
            result.push(row.finish());
        }
        Ok((result, total, exhausted))
    }
}
