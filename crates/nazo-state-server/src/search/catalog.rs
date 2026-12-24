//! The stored schema is authoritative across independent embedded sessions.
use super::{CATALOG, Indices, invalid};
use crate::engine::Engine;
use nazo_state::{
    DatabaseId,
    native::search::{Schema, SearchIndex, order},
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
    u64,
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
    /// Optional limits for actual planner visits and bytes read.
    pub scan_limits: Option<(usize, usize)>,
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

/// Bounds on the native planner's actual borrowed visits. No
/// extra keyspace scan or copy is needed to estimate catalog work.
struct CatalogBudget<'a> {
    read: &'a dyn nazo_state::TransactionRead,
    remaining: std::cell::Cell<usize>,
    bytes: std::cell::Cell<usize>,
    exhausted: std::cell::Cell<bool>,
}
impl<'a> CatalogBudget<'a> {
    fn new(read: &'a dyn nazo_state::TransactionRead, (visits, bytes): (usize, usize)) -> Self {
        Self {
            read,
            remaining: std::cell::Cell::new(visits),
            bytes: std::cell::Cell::new(bytes),
            exhausted: std::cell::Cell::new(false),
        }
    }
    fn charge(&self, bytes: usize) -> io::Result<()> {
        if let (Some(work), Some(bytes)) = (
            self.remaining.get().checked_sub(1),
            self.bytes.get().checked_sub(bytes),
        ) {
            self.remaining.set(work);
            self.bytes.set(bytes);
            Ok(())
        } else {
            self.exhausted.set(true);
            Err(invalid("ERR script search catalog exceeds work budget"))
        }
    }
}
impl nazo_state::TransactionRead for CatalogBudget<'_> {
    fn entry(&self, key: &[u8]) -> Option<nazo_state::EntryRef<'_, [u8]>> {
        let row = self.read.entry(key);
        self.charge(
            key.len()
                .saturating_add(row.map_or(0, |entry| entry.value.len())),
        )
        .ok()?;
        row
    }
    fn command_time(&self) -> Instant {
        self.read.command_time()
    }
    fn visit(&self, visitor: &mut nazo_state::TransactionVisitor<'_>) -> io::Result<()> {
        self.read.visit(&mut |key, entry| {
            self.charge(key.len().saturating_add(entry.value.len()))?;
            visitor(key, entry)
        })
    }
    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.read.visit_stored_keys(&mut |key| {
            self.charge(key.len())?;
            visitor(key)
        })
    }
}

fn serialize_bounded(value: &impl serde::Serialize, limit: usize) -> io::Result<Vec<u8>> {
    struct Image {
        bytes: Vec<u8>,
        limit: usize,
    }
    impl io::Write for Image {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
                return Err(invalid("ERR script search catalog exceeds work budget"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut image = Image {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut image, value).map_err(|error| {
        // The only writer failure is a checked resource bound. Preserve
        // its command-error kind so pcall can observe it, not lose the TCP
        // connection due to an apparent backend failure.
        if error.is_io() {
            invalid("ERR script search catalog exceeds work budget")
        } else {
            io::Error::other(error)
        }
    })?;
    Ok(image.bytes)
}

impl State {
    pub fn reload(&mut self, db: &impl Engine) -> io::Result<()> {
        let stale = db.index_projection_get(CATALOG, |raw| {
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
            // Alias/dictionary edits reuse the exact same document and graph
            // state. A schema extension may reuse compatible existing columns.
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
                    Some(SearchIndex::new(schema)?)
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
    pub(super) fn check_mutation_size(
        &self,
        args: crate::resp::Args<'_>,
        max_bytes: usize,
    ) -> io::Result<()> {
        let bytes = args
            .tail(0)
            .fold(self.image.as_ref().map_or(0, Vec::len), |sum, word| {
                sum.saturating_add(word.len() + 32)
            });
        if bytes > max_bytes {
            return Err(invalid("ERR script search catalog exceeds work budget"));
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
            let value = (schemas, aliases, dicts.iter().collect::<Vec<_>>(), epoch);
            let bytes = if let Some((_, max_bytes)) = options.scan_limits {
                serialize_bounded(&value, max_bytes.min(crate::limits::MAX_BULK))?
            } else {
                serde_json::to_vec(&value).map_err(io::Error::other)?
            };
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
        let defer_scan = db.is_staged() && options.scan_limits.is_none();
        let committed = db.index_projection_scope(|read| {
            if read.entry(CATALOG).map(|v| v.value) != self.image.as_deref() {
                return Ok((Vec::new(), false));
            }
            let budget = options
                .scan_limits
                .map(|limits| CatalogBudget::new(read, limits));
            let read: &dyn nazo_state::TransactionRead =
                budget.as_ref().map_or(read, |budget| budget);
            let changes = (|| -> io::Result<_> {
                Ok(
                    if let Some(database) = options.delete_documents
                        && let Some(name) = drop
                    {
                        order::drop_index_changes(read, image.as_deref().unwrap(), name, database)?
                    } else if !changed {
                        if defer_scan {
                            Vec::new()
                        } else {
                            order::rescan(
                                read,
                                &BTreeSet::from([add.unwrap().0.to_vec()]),
                                db.search_indexing_options(),
                            )?
                        }
                    } else if defer_scan || options.scan == Scan::Skip {
                        order::catalog_changes_without_scan(read, image.as_deref())?
                    } else if force_scan {
                        order::catalog_changes_rescan(
                            read,
                            image.as_deref().unwrap(),
                            add.unwrap().0,
                            db.search_indexing_options(),
                        )?
                    } else {
                        order::catalog_changes(
                            read,
                            image.as_deref(),
                            db.search_indexing_options(),
                        )?
                    },
                )
            })();
            if budget.as_ref().is_some_and(|budget| budget.exhausted.get()) {
                return Err(invalid("ERR script search catalog exceeds work budget"));
            }
            // The transaction owner checks authority on any derived public
            // edits before publication; the planner need not identify callers.
            Ok((changes?, true))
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
        if defer_scan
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
        #[cfg(feature = "replication")] primary: Option<&crate::replication::primary::Primary>,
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
            #[cfg(feature = "replication")]
            let mut bytes = b"FT.DROPINDEX".to_vec();
            #[cfg(feature = "replication")]
            let offset = bytes.len();
            #[cfg(feature = "replication")]
            bytes.extend_from_slice(&name);
            #[cfg(feature = "replication")]
            bytes.extend_from_slice(b"DD");
            #[cfg(feature = "replication")]
            let spans = [
                (0, offset),
                (offset, offset + name.len()),
                (offset + name.len(), bytes.len()),
            ];
            #[cfg(feature = "replication")]
            let args = crate::resp::Args::from_spans(&bytes, &spans);
            #[cfg(feature = "replication")]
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
            #[cfg(feature = "replication")]
            crate::replication::effects::drop_index(&name);
            #[cfg(feature = "replication")]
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
