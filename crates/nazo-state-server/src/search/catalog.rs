//! The stored schema is authoritative across independent embedded sessions.
use super::{CATALOG, Indices, invalid};
use crate::engine::Engine;
use nazo_state::native::search::{Schema, SearchIndex, order};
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
#[derive(Default)]
pub(super) struct State {
    image: Option<Vec<u8>>,
    pub indices: Indices,
    pub aliases: Aliases,
    pub dictionaries: Dictionaries,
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
            };
        }
        Ok(())
    }
    pub fn save(
        &mut self,
        db: &impl Engine,
        add: Option<(&[u8], &Schema)>,
        drop: Option<&[u8]>,
        aliases: &Aliases,
        dictionaries: Option<&Dictionaries>,
    ) -> io::Result<()> {
        let schemas = self
            .indices
            .iter()
            .filter(|(n, _)| Some(n.as_slice()) != drop)
            .map(|(n, i)| (n.as_slice(), i.schema()))
            .chain(add)
            .collect::<Vec<_>>();
        let dicts = dictionaries.unwrap_or(&self.dictionaries);
        let image = {
            let aliases = aliases.iter().collect::<Vec<_>>();
            let bytes = serde_json::to_vec(&(schemas, aliases, dicts.iter().collect::<Vec<_>>()))
                .map_err(io::Error::other)?;
            if bytes.len() > crate::limits::MAX_BULK {
                return Err(invalid("ERR search catalog exceeds limit"));
            }
            Some(bytes)
        };
        if image == self.image {
            return Ok(());
        }
        let committed = db.command_scope(|read| {
            if read.entry(CATALOG).map(|v| v.value) != self.image.as_deref() {
                return Ok((Vec::new(), false));
            }
            Ok((order::catalog_changes(read, image.as_deref())?, true))
        })?;
        if !committed {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.image = image;
        Ok(())
    }
    pub fn resolve<'a>(&'a self, key: &'a [u8]) -> &'a [u8] {
        if self.indices.contains_key(key) {
            return key;
        }
        self.aliases.get(key).map_or(key, Vec::as_slice)
    }
}
