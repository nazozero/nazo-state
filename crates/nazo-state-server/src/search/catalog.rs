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
};

pub(super) type Aliases = BTreeMap<Vec<u8>, Vec<u8>>;
pub(super) type Dictionaries = BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>;
type Stored = (
    Vec<(Vec<u8>, Schema)>,
    Vec<(Vec<u8>, Vec<u8>)>,
    Vec<(Vec<u8>, BTreeSet<Vec<u8>>)>,
);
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
    pub indices: Indices,
    pub aliases: Aliases,
    pub dictionaries: Dictionaries,
    pub pending_scans: BTreeSet<Vec<u8>>,
}

impl State {
    pub fn reload(&mut self, db: &impl Engine) -> io::Result<()> {
        let stale = db.get(CATALOG, |raw| {
            (raw != self.image.as_deref()).then(|| raw.map(<[u8]>::to_vec))
        })?;
        if let Some(image) = stale {
            let (indices, aliases, dictionaries): Stored = image
                .as_deref()
                .map(serde_json::from_slice)
                .transpose()
                .map_err(io::Error::other)?
                .unwrap_or_default();
            let indices = indices
                .into_iter()
                .map(|(k, mut s)| {
                    s.identity = k.clone();
                    Ok((k, SearchIndex::new(s)?))
                })
                .collect::<io::Result<_>>()?;
            *self = Self {
                image,
                indices,
                aliases: aliases.into_iter().collect(),
                dictionaries: dictionaries.into_iter().collect(),
                pending_scans: BTreeSet::new(),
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
        let image = {
            let aliases = aliases.iter().collect::<Vec<_>>();
            let bytes = serde_json::to_vec(&(schemas, aliases, dicts.iter().collect::<Vec<_>>()))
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
                    order::rescan(read, &BTreeSet::from([add.unwrap().0.to_vec()]))?
                }
            } else if E::STAGED || options.scan == Scan::Skip {
                order::catalog_changes_without_scan(read, image.as_deref())?
            } else {
                order::catalog_changes(read, image.as_deref())?
            };
            Ok((changes, true))
        })?;
        if !committed {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.image = image;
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
}
