//! The stored schema is authoritative across independent embedded sessions.
use super::{CATALOG, Indices, invalid};
use crate::engine::Engine;
use nazo_state::{
    DatabaseId,
    native::search::{CatalogIndex, Schema, order},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

pub(super) type Aliases = BTreeMap<Vec<u8>, Vec<u8>>;
pub(super) type Dictionaries = BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>;
#[derive(Default, serde::Deserialize)]
struct Stored(
    Vec<(Vec<u8>, Schema)>,
    Vec<(Vec<u8>, Vec<u8>)>,
    Vec<(Vec<u8>, BTreeSet<Vec<u8>>)>,
    #[serde(default)] u64,
);

static IDENTITY: AtomicU64 = AtomicU64::new(0);

pub(crate) fn new_identity() -> io::Result<u64> {
    let mut observed = IDENTITY.load(Ordering::Relaxed);
    loop {
        let next = observed
            .checked_add(1)
            .ok_or_else(|| invalid("ERR search catalog identity exhausted"))?;
        match IDENTITY.compare_exchange_weak(observed, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Ok(next),
            Err(current) => observed = current,
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Scan {
    #[default]
    Auto,
    Skip,
    Force,
}
#[derive(Default)]
pub(super) struct SaveOptions<'a> {
    pub dictionaries: Option<&'a Dictionaries>,
    pub delete_documents: Option<DatabaseId>,
    pub scan: Scan,
}

#[derive(Default)]
pub(super) struct State {
    image: Option<Vec<u8>>,
    epoch: u64,
    pub indices: Indices,
    pub aliases: Aliases,
    pub dictionaries: Dictionaries,
    pub pending_scans: BTreeSet<Vec<u8>>,
    idle: BTreeMap<Vec<u8>, Idle>,
}
struct Idle {
    instance: (u64, u64),
    seconds: i64,
    deadline: Option<Instant>,
}
impl Idle {
    fn reset(&mut self) {
        self.deadline = Instant::now().checked_add(Duration::from_millis(
            self.seconds.wrapping_mul(1000).max(0) as u64,
        ));
    }
}

impl State {
    pub fn reload(&mut self, db: &impl Engine) -> io::Result<()> {
        let stale = db.get(CATALOG, |raw| {
            (raw != self.image.as_deref()).then(|| raw.map(<[u8]>::to_vec))
        })?;
        if let Some(image) = stale {
            let Stored(schemas, aliases, dictionaries, epoch) = image
                .as_deref()
                .map(serde_json::from_slice)
                .transpose()
                .map_err(io::Error::other)?
                .unwrap_or_default();
            IDENTITY.fetch_max(
                schemas
                    .iter()
                    .map(|(_, schema)| schema.incarnation)
                    .chain([epoch])
                    .max()
                    .unwrap_or_default(),
                Ordering::Relaxed,
            );
            // Validate replacements before taking ownership of live indices.
            // Metadata reads keep one validated description per unused index.
            // Alias/dictionary edits reuse exact live state; an active schema
            // extension prepares its resources before taking any previous entry.
            let mut prepared = BTreeMap::new();
            for (name, mut schema) in schemas {
                schema.identity = name.clone();
                let unchanged = self.epoch == epoch
                    && self
                        .indices
                        .get(&name)
                        .is_some_and(|old| old.schema() == &schema);
                let replacement = if unchanged {
                    None
                } else {
                    let mut index = CatalogIndex::new(schema)?;
                    if self.epoch == epoch
                        && self.indices.get(&name).is_some_and(CatalogIndex::is_loaded)
                    {
                        // A live replacement must prepare its resources before
                        // any previous index is removed from the catalog.
                        index.activate();
                    }
                    Some(index)
                };
                if prepared.insert(name, replacement).is_some() {
                    return Err(invalid("ERR duplicate index in search catalog"));
                }
            }
            let mut previous = std::mem::take(&mut self.indices);
            let indices: Indices = prepared
                .into_iter()
                .map(|(name, replacement)| {
                    let old = previous.remove(&name);
                    let index = match replacement {
                        None => old.unwrap(),
                        Some(mut index) => {
                            if self.epoch == epoch
                                && let Some(old) = old
                            {
                                index.retain_documents(old);
                            }
                            index
                        }
                    };
                    (name, index)
                })
                .collect();
            let mut idle = std::mem::take(&mut self.idle);
            idle.retain(|name, timer| {
                indices.get(name).is_some_and(|index| {
                    timer.instance == (index.schema().incarnation, epoch)
                        && index.schema().options.temporary_seconds == Some(timer.seconds)
                })
            });
            for (name, index) in &indices {
                if let Some(seconds) = index.schema().options.temporary_seconds {
                    idle.entry(name.clone()).or_insert_with(|| {
                        let mut timer = Idle {
                            instance: (index.schema().incarnation, epoch),
                            seconds,
                            deadline: None,
                        };
                        timer.reset();
                        timer
                    });
                }
            }
            *self = Self {
                image,
                epoch,
                indices,
                aliases: aliases.into_iter().collect(),
                dictionaries: dictionaries.into_iter().collect(),
                pending_scans: BTreeSet::new(),
                idle,
            };
        }
        Ok(())
    }
    pub fn save<E: Engine>(
        &mut self,
        db: &E,
        add: Option<(&[u8], &Schema)>,
        drop: Option<&[u8]>,
        aliases: &Aliases,
        options: SaveOptions<'_>,
    ) -> io::Result<()> {
        let schemas = self
            .indices
            .iter()
            .filter(|(n, _)| Some(n.as_slice()) != drop)
            .map(|(n, i)| (n.as_slice(), i.schema()))
            .chain(add)
            .collect::<Vec<_>>();
        let dicts = options.dictionaries.unwrap_or(&self.dictionaries);
        let epoch = if self.image.is_none() {
            new_identity()?
        } else {
            self.epoch
        };
        let image = {
            let aliases = aliases.iter().collect::<Vec<_>>();
            let bytes =
                serde_json::to_vec(&(schemas, aliases, dicts.iter().collect::<Vec<_>>(), epoch))
                    .map_err(io::Error::other)?;
            if bytes.len() > crate::limits::MAX_BULK {
                return Err(invalid("ERR search catalog exceeds limit"));
            }
            Some(bytes)
        };
        let changed = image != self.image;
        let force_scan = options.scan == Scan::Force && add.is_some();
        if !changed && !force_scan {
            return Ok(());
        }
        let committed = db.command_scope(|read| {
            if read.entry(CATALOG).map(|v| v.value) != self.image.as_deref() {
                return Ok((Vec::new(), false));
            }
            let changes = if let Some(database) = options.delete_documents
                && let Some(name) = drop
            {
                order::drop_index_changes(read, image.as_deref().unwrap(), name, database)?
            } else if !changed {
                if E::STAGED {
                    Vec::new()
                } else {
                    order::rescan(
                        read,
                        &BTreeSet::from([add.unwrap().0.to_vec()]),
                        db.search_indexing_options(),
                    )?
                }
            } else if E::STAGED || options.scan == Scan::Skip {
                order::catalog_changes_without_scan(read, image.as_deref())?
            } else if force_scan {
                order::catalog_changes_rescan(
                    read,
                    image.as_deref().unwrap(),
                    add.unwrap().0,
                    db.search_indexing_options(),
                )?
            } else {
                order::catalog_changes(read, image.as_deref(), db.search_indexing_options())?
            };
            Ok((changes, true))
        })?;
        if !committed {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.image = image;
        self.epoch = epoch;
        if let Some(name) = drop {
            self.idle.remove(name);
        }
        if let Some((name, schema)) = add
            && let Some(seconds) = schema.options.temporary_seconds
        {
            let mut timer = Idle {
                instance: (schema.incarnation, epoch),
                seconds,
                deadline: None,
            };
            timer.reset();
            self.idle.insert(name.to_vec(), timer);
        }
        if let Some(name) = drop
            && add.is_none_or(|(replacement, _)| replacement != name)
        {
            self.pending_scans.remove(name);
        }
        if E::STAGED
            && options.scan != Scan::Skip
            && let Some((name, _)) = add
        {
            self.pending_scans.insert(name.to_vec());
        }
        Ok(())
    }
    pub fn resolve<'a>(&'a self, key: &'a [u8]) -> &'a [u8] {
        if self.indices.contains_key(key) {
            return key;
        }
        self.aliases.get(key).map_or(key, Vec::as_slice)
    }

    pub fn touch(&mut self, name: &[u8]) {
        if let Some(timer) = self.idle.get_mut(name) {
            timer.reset();
        }
    }

    pub fn expire(
        &mut self,
        db: &impl Engine,
        primary: Option<&crate::replication::primary::Primary>,
    ) -> io::Result<()> {
        if self.idle.is_empty() {
            return Ok(());
        }
        let now = Instant::now();
        let expired: Vec<_> = self
            .idle
            .iter()
            .filter(|(_, timer)| timer.deadline.is_some_and(|deadline| deadline <= now))
            .map(|(name, _)| name.clone())
            .collect();
        for name in expired {
            let mut bytes = b"FT.DROPINDEX".to_vec();
            let offset = bytes.len();
            bytes.extend_from_slice(&name);
            bytes.extend_from_slice(b"DD");
            let spans = [
                (0, offset),
                (offset, offset + name.len()),
                (offset + name.len(), bytes.len()),
            ];
            let args = crate::resp::Args::from_spans(&bytes, &spans);
            let effect = crate::replication::effects::Command::begin_enabled(
                db,
                0,
                args,
                db.replication_active() || primary.is_some_and(|primary| primary.active()),
            );
            let mut aliases = self.aliases.clone();
            aliases.retain(|_, target| *target != name);
            self.save(
                db,
                None,
                Some(&name),
                &aliases,
                SaveOptions {
                    delete_documents: Some(DatabaseId(0)),
                    ..Default::default()
                },
            )?;
            self.indices.remove(&name);
            self.aliases = aliases;
            crate::replication::effects::drop_index(&name);
            effect.finish_to(db, 0, args, crate::resp::OK, primary);
        }
        Ok(())
    }

    pub fn instance(&self, name: &[u8]) -> Option<(u64, u64)> {
        self.indices
            .get(self.resolve(name))
            .map(|index| (index.schema().incarnation, self.epoch))
    }
}

#[cfg(test)]
mod lazy_contract_tests;
