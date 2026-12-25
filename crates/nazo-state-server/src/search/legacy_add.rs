//! The historical document command writes ordinary hashes. Its preconditions,
//! metadata defaults and source/index edits share one native storage scope.
use super::{
    catalog,
    expression::{Expr, Value},
    invalid,
};
use crate::commands::CommandBudget as _;
use crate::{
    commands::Adapter,
    engine::Engine,
    pipeline::{Rows, Staged},
    resp::Args,
    transaction::ScopeRows,
};
use nazo_state::{
    Change, DatabaseId,
    native::{
        Native, WriteIntent,
        search::{DocumentKind, Schema, SearchIndex, document_fields, validate_language},
        value_type,
    },
};
use std::{borrow::Cow, cell::Cell, collections::BTreeSet, io};

struct Options<'a> {
    score: f64,
    replace: bool,
    partial: bool,
    no_create: bool,
    language: Option<&'a [u8]>,
    payload: Option<&'a [u8]>,
    condition: Option<&'a [u8]>,
    fields: Vec<(&'a [u8], &'a [u8])>,
}
impl<'a> Options<'a> {
    fn parse(a: Args<'a>) -> io::Result<Self> {
        let score = nazo_state::native::parse_float(a.at(3))
            .map_err(|_| invalid("SEARCH_ADD_ARGS Could not parse document score"))?;
        if score < 0. || score > 1. {
            return Err(invalid("SEARCH_ADD_ARGS Score must be between 0 and 1"));
        }
        let mut options = Self {
            score,
            replace: false,
            partial: false,
            no_create: false,
            language: None,
            payload: None,
            condition: None,
            fields: Vec::new(),
        };
        let mut i = 4;
        let mut found = false;
        while i < a.len() {
            let word = a.at(i);
            i += 1;
            if word.eq_ignore_ascii_case(b"FIELDS") {
                if !(a.len() - i).is_multiple_of(2) {
                    return Err(invalid(
                        "SEARCH_ADD_ARGS Fields must be specified in FIELD VALUE pairs",
                    ));
                }
                while i < a.len() {
                    options.fields.push((a.at(i), a.at(i + 1)));
                    i += 2;
                }
                found = true;
                break;
            } else if word.eq_ignore_ascii_case(b"REPLACE") {
                options.replace = true;
            } else if word.eq_ignore_ascii_case(b"PARTIAL") {
                options.partial = true;
            } else if word.eq_ignore_ascii_case(b"NOCREATE") {
                options.no_create = true;
            } else if [b"LANGUAGE".as_slice(), b"PAYLOAD", b"IF"]
                .iter()
                .any(|name| word.eq_ignore_ascii_case(name))
            {
                let value = a.get(i).ok_or_else(|| {
                    invalid(format!(
                        "SEARCH_ADD_ARGS Parsing error for document option {}: Expected an argument, but none provided",
                        String::from_utf8_lossy(&word.to_ascii_uppercase())
                    ))
                })?;
                i += 1;
                if word.eq_ignore_ascii_case(b"LANGUAGE") {
                    options.language = Some(value);
                } else if word.eq_ignore_ascii_case(b"PAYLOAD") {
                    options.payload = Some(value);
                } else {
                    options.condition = Some(value);
                }
            } else {
                return Err(invalid(format!(
                    "SEARCH_ADD_ARGS Unknown keyword `{}` provided",
                    String::from_utf8_lossy(word)
                )));
            }
        }
        if !found {
            return Err(invalid("SEARCH_ADD_ARGS No field list found"));
        }
        if let Some(language) = options.language {
            // Reuse schema validation, including its complete supported language set.
            validate_language(&String::from_utf8_lossy(language).to_ascii_lowercase())
                .map_err(|_| invalid("SEARCH_ADD_ARGS Unsupported language"))?;
        }
        Ok(options)
    }
}

struct Mutation<'a> {
    options: &'a Options<'a>,
    schema: &'a Schema,
    previous: &'a Schema,
    canonical: &'a [u8],
    fields: &'a [(&'a [u8], &'a [u8])],
    catalog_written: Cell<bool>,
    scan_limits: Option<(usize, usize)>,
}
struct Decision {
    exists: bool,
    accepted: bool,
}

impl Mutation<'_> {
    fn apply(
        &self,
        db: &impl Engine,
        state: &mut catalog::State,
        physical: &[u8],
    ) -> io::Result<Decision> {
        let decision = db.get(physical, |raw| -> io::Result<_> {
            let Some(raw) = raw else {
                if self.options.no_create {
                    return Err(invalid("SEARCH_DOC_NOT_FOUND Document does not exist"));
                }
                return Ok(Decision {
                    exists: false,
                    accepted: true,
                });
            };
            if value_type(raw)? != "hash" {
                return Err(invalid("SEARCH_REDIS_KEY_TYPE_BAD Invalid Redis key"));
            }
            if !self.options.replace {
                return Err(invalid("SEARCH_DOCUMENT_EXISTS Document already exists"));
            }
            let Some(condition) = self.options.condition else {
                return Ok(Decision {
                    exists: true,
                    accepted: true,
                });
            };
            let expression = Expr::parse(condition)?;
            let available: BTreeSet<_> = self
                .previous
                .fields
                .iter()
                .map(|field| field.name.clone())
                .collect();
            expression.validate(&available)?;
            let now = crate::engine::clock()
                .sample_at(db.command_time())
                .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |elapsed| elapsed.as_millis() as u64);
            let content = document_fields(DocumentKind::Hash, raw, now)?;
            let entries = content
                .as_ref()
                .map(|content| content.iter().map(|items| items.collect::<Vec<_>>()))
                .transpose()?
                .unwrap_or_default();
            let value = expression.evaluate(&|name| {
                let path = self
                    .previous
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .map_or(name, |field| field.source.as_slice());
                entries.iter().find_map(|(field, value)| {
                    (*field == path).then_some(Value::Bytes(Cow::Borrowed(*value)))
                })
            });
            match value {
                Ok(value) => Ok(Decision {
                    exists: true,
                    accepted: value.truth(),
                }),
                Err(error)
                    if error.get_ref().is_some_and(|e| {
                        e.is::<nazo_state::native::search::expression::MissingProperty>()
                    }) =>
                {
                    Ok(Decision {
                        exists: true,
                        accepted: false,
                    })
                }
                Err(error) => Err(error),
            }
        })??;
        if !decision.accepted {
            return Ok(decision);
        }
        if self.schema != self.previous {
            let aliases = state.aliases.clone();
            state.save(
                db,
                Some((self.canonical, self.schema)),
                Some(self.canonical),
                &aliases,
                catalog::SaveOptions {
                    scan: catalog::Scan::Skip,
                    scan_limits: self.scan_limits,
                    ..Default::default()
                },
            )?;
            self.catalog_written.set(true);
        }
        if decision.exists && !self.options.partial {
            db.indexed_update(physical, WriteIntent::All, |_| (Change::Delete, ()))?;
        }
        if !self.fields.is_empty() {
            Native::new(Adapter::new(db)).hset_multiple(physical, self.fields)?;
        }
        Ok(decision)
    }
}

pub(super) fn execute<E: Engine>(
    db: &E,
    id: DatabaseId,
    state: &mut catalog::State,
    canonical: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let max_value_bytes = execution.budget.max_value_bytes();
    let scan_limits = execution.budget.collection_work().zip(max_value_bytes);
    if let Some(max_bytes) = max_value_bytes {
        state.check_mutation_size(a, max_bytes)?;
        id.with_key(a.at(2), |physical| {
            db.routing_entry(physical, db.command_time(), |_| ())
        })?;
    }
    let options = Options::parse(a)?;
    let mut schema = state.indices.get(canonical).unwrap().schema().clone();
    let previous = schema.clone();
    let mut fields = options.fields.clone();
    if options.score != 1. || options.partial {
        fields.push((b"__score", a.at(3)));
        schema
            .options
            .score_field
            .get_or_insert_with(|| b"__score".to_vec());
    }
    if let Some(language) = options.language {
        fields.push((b"__language", language));
        schema
            .options
            .language_field
            .get_or_insert_with(|| b"__language".to_vec());
    }
    if let Some(payload) = options.payload {
        fields.push((b"__payload", payload));
        schema
            .options
            .payload_field
            .get_or_insert_with(|| b"__payload".to_vec());
    }
    let changed_schema = schema != previous;
    let mutation = Mutation {
        options: &options,
        schema: &schema,
        previous: &previous,
        canonical,
        fields: &fields,
        catalog_written: Cell::new(false),
        scan_limits,
    };
    let result = id.with_key(a.at(2), |physical| {
        if db.is_staged() && max_value_bytes.is_none() {
            mutation.apply(db, state, physical)
        } else {
            db.index_projection_scope(|read| {
                let mut rows = ScopeRows::new(read);
                let result = {
                    let stage = Staged::new(&[], &mut rows)
                        .with_memory_view(db.memory_view())
                        .with_index_state(db)
                        .with_lazy_expiry(db.lazy_expiry_enabled());
                    mutation.apply(&stage, state, physical)?
                };
                if let Some(max_bytes) = max_value_bytes
                    && rows
                        .lookup(physical)
                        .is_some_and(|entry| entry.value.len() > max_bytes)
                {
                    return Err(invalid("ERR value exceeds budget"));
                }
                let (edits, _) = rows.finish();
                Ok((edits, result))
            })
        }
    });
    let decision = match result {
        Ok(result) => result,
        Err(error) => {
            // A failed outer commit must not retain a tentative catalog image.
            if mutation.catalog_written.get() {
                *state = Default::default();
            }
            return Err(error);
        }
    };
    if !decision.accepted {
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Status(b"NOADD"));
            return Ok(());
        }
        out.extend_from_slice(b"+NOADD\r\n");
        return Ok(());
    }
    if changed_schema {
        let mut replacement = SearchIndex::new(schema)?;
        replacement.retain_documents(state.indices.remove(canonical).unwrap());
        state.indices.insert(canonical.to_vec(), replacement);
    }
    #[cfg(feature = "replication")]
    {
        // Conditions have already been decided under the native scope. Replay the
        // accepted mutation, clearing any expired predecessor on a replica first.
        let mut words = vec![
            b"FT.ADD".as_slice(),
            canonical,
            a.at(2),
            a.at(3),
            b"REPLACE",
        ];
        if options.partial {
            words.push(b"PARTIAL");
        }
        if let Some(language) = options.language {
            words.extend([b"LANGUAGE".as_slice(), language]);
        }
        if let Some(payload) = options.payload {
            words.extend([b"PAYLOAD".as_slice(), payload]);
        }
        words.push(b"FIELDS");
        for (field, value) in &options.fields {
            words.extend([*field, *value]);
        }
        if decision.exists {
            crate::replication::effects::canonical(&words);
        } else {
            crate::replication::effects::canonical_sequence(&[&[b"DEL", a.at(2)], &words]);
        }
    }
    super::catalog_status(out, execution);
    Ok(())
}
