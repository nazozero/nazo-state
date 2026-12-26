//! Prepare one complete source catalog before changing any live Lua library.
use crate::rdb::function_payload as codec;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::SyncSender,
};

use super::{LibraryVm, Prepared, invalid};

pub(super) type Libraries = BTreeMap<Vec<u8>, LibraryVm>;

pub(in super::super) enum RestorePolicy {
    Append,
    Replace,
    Flush,
}

pub(in super::super) enum Mutation {
    Load {
        source: Vec<u8>,
        replace: bool,
    },
    Restore {
        sources: Vec<Vec<u8>>,
        policy: RestorePolicy,
    },
    Remove(Vec<u8>),
    Flush {
        asynchronous: bool,
    },
}

enum Removal {
    None,
    One(Vec<u8>),
    Replaced,
    All,
}

pub(super) struct Plan {
    additions: Libraries,
    removal: Removal,
    asynchronous: bool,
}

impl Plan {
    fn retains(&self, name: &[u8]) -> bool {
        match &self.removal {
            Removal::None => true,
            Removal::One(removed) => name != removed,
            Removal::Replaced => !self.additions.contains_key(name),
            Removal::All => false,
        }
    }

    pub(super) fn apply(self, libraries: &mut Libraries, published: SyncSender<()>) {
        if self.asynchronous {
            // Both logical catalog and live dispatch have switched before
            // replying. Reclaim the old interpreter heap on its owner thread.
            let mut old = std::mem::replace(libraries, self.additions);
            let _ = published.send(());
            old.clear();
        } else {
            libraries.retain(|name, _| self.retains(name));
            libraries.extend(self.additions);
            let _ = published.send(());
        }
    }
}

/// Only the first displaced value of each touched name is needed on abort.
/// Existing VMs (including their captured upvalues) are never cloned.
#[derive(Default)]
pub(super) struct Undo(BTreeMap<Vec<u8>, Option<LibraryVm>>);

impl Undo {
    pub(super) fn apply(&mut self, libraries: &mut Libraries, plan: Plan) {
        let removed: Vec<_> = libraries
            .keys()
            .filter(|name| !plan.retains(name))
            .cloned()
            .collect();
        for name in removed {
            let original = libraries.remove(&name);
            self.0.entry(name).or_insert(original);
        }
        for (name, vm) in plan.additions {
            self.0.entry(name.clone()).or_insert(None);
            libraries.insert(name, vm);
        }
    }

    pub(super) fn rollback(self, libraries: &mut Libraries) {
        for (name, original) in self.0 {
            if let Some(vm) = original {
                libraries.insert(name, vm);
            } else {
                libraries.remove(&name);
            }
        }
    }
}

pub(super) fn compile(sources: &[Vec<u8>]) -> omnilua::Result<Libraries> {
    if sources.len() > codec::MAX_LIBRARIES {
        return Err(invalid("too many function libraries"));
    }
    let mut libraries = BTreeMap::new();
    let mut functions = BTreeSet::new();
    for source in sources {
        let candidate = LibraryVm::load(source)?;
        if libraries.contains_key(candidate.name()) {
            return Err(invalid("library already exists"));
        }
        for name in candidate.functions.keys() {
            if !functions.insert(name.clone()) {
                return Err(invalid("function already exists"));
            }
        }
        libraries.insert(candidate.name().to_vec(), candidate);
    }
    Ok(libraries)
}

pub(super) fn stage(live: &Libraries, mutation: Mutation) -> omnilua::Result<(Plan, Prepared)> {
    let (additions, removal, name, asynchronous) = match mutation {
        Mutation::Load { source, replace } => {
            let candidate = LibraryVm::load(&source)?;
            let name = candidate.name().to_vec();
            let removal = if replace {
                Removal::Replaced
            } else {
                Removal::None
            };
            (
                BTreeMap::from([(name.clone(), candidate)]),
                removal,
                name,
                false,
            )
        }
        Mutation::Restore { sources, policy } => {
            let removal = match policy {
                RestorePolicy::Append => Removal::None,
                RestorePolicy::Replace => Removal::Replaced,
                RestorePolicy::Flush => Removal::All,
            };
            (compile(&sources)?, removal, Vec::new(), false)
        }
        Mutation::Remove(name) => {
            if !live.contains_key(&name) {
                return Err(invalid("Library not found"));
            }
            (BTreeMap::new(), Removal::One(name), Vec::new(), false)
        }
        Mutation::Flush { asynchronous } => {
            (BTreeMap::new(), Removal::All, Vec::new(), asynchronous)
        }
    };
    let plan = Plan {
        additions,
        removal,
        asynchronous,
    };
    let mut final_catalog: BTreeMap<&[u8], &LibraryVm> = live
        .iter()
        .filter(|(name, _)| plan.retains(name))
        .map(|(name, library)| (name.as_slice(), library))
        .collect();
    let live_remainder: BTreeSet<_> = final_catalog
        .values()
        .flat_map(|library| library.functions.keys().map(Vec::as_slice))
        .collect();
    for (library_name, library) in &plan.additions {
        if final_catalog.insert(library_name, library).is_some() {
            return Err(invalid("library already exists"));
        }
        if library
            .functions
            .keys()
            .any(|name| live_remainder.contains(name.as_slice()))
        {
            return Err(invalid("function already exists"));
        }
    }
    let raw = encode(final_catalog.values().copied()).map_err(|e| invalid(&e.to_string()))?;
    Ok((plan, Prepared { name, raw }))
}

pub(super) fn encode<'a>(
    libraries: impl Iterator<Item = &'a LibraryVm>,
) -> std::io::Result<Vec<u8>> {
    let sources: Vec<_> = libraries.map(|library| library.source.as_slice()).collect();
    codec::encode(&sources, codec::MAX_LIBRARIES, codec::MAX_BYTES)
}

pub(super) fn list(
    libraries: &Libraries,
    pattern: Option<&[u8]>,
    code: bool,
    version: crate::resp_codec::RespVersion,
) -> Vec<u8> {
    use crate::{commands::scan::MATCH_WORK, resp, resp_codec::RespVersion};
    let pattern = pattern.map(nazo_state::ByteGlob::new);
    let rows: Vec<_> = libraries
        .values()
        .filter(|library| {
            pattern
                .as_ref()
                .is_none_or(|p| p.matches_ascii_lowercase(library.name(), MATCH_WORK))
        })
        .collect();
    let resp3 = version == RespVersion::Resp3;
    let mut out = Vec::new();
    let map = |out: &mut Vec<u8>, count| {
        resp::aggregate_header(
            out,
            if resp3 { b'%' } else { b'*' },
            if resp3 { count } else { 2 * count },
        );
    };
    resp::array(&mut out, rows.len());
    for library in rows {
        map(&mut out, if code { 4 } else { 3 });
        resp::bulk(&mut out, Some(b"library_name"));
        resp::bulk(&mut out, Some(library.name()));
        resp::bulk(&mut out, Some(b"engine"));
        resp::bulk(&mut out, Some(b"LUA"));
        resp::bulk(&mut out, Some(b"functions"));
        resp::array(&mut out, library.functions.len());
        for function in library.functions.values() {
            map(&mut out, 3);
            resp::bulk(&mut out, Some(b"name"));
            resp::bulk(&mut out, Some(&function.name));
            resp::bulk(&mut out, Some(b"description"));
            if resp3 && function.description.is_none() {
                out.extend_from_slice(b"_\r\n");
            } else {
                resp::bulk(&mut out, function.description.as_deref());
            }
            resp::bulk(&mut out, Some(b"flags"));
            resp::aggregate_header(
                &mut out,
                if resp3 { b'~' } else { b'*' },
                usize::from(function.policy.no_writes)
                    + usize::from(function.policy.no_cluster)
                    + usize::from(function.policy.allow_oom)
                    + usize::from(function.policy.allow_stale)
                    + usize::from(function.policy.allow_cross_slot)
                    + usize::from(function.policy.global_scope),
            );
            if function.policy.no_writes {
                out.extend_from_slice(b"+no-writes\r\n");
            }
            if function.policy.allow_oom {
                out.extend_from_slice(b"+allow-oom\r\n");
            }
            if function.policy.allow_stale {
                out.extend_from_slice(b"+allow-stale\r\n");
            }
            if function.policy.no_cluster {
                out.extend_from_slice(b"+no-cluster\r\n");
            }
            if function.policy.global_scope {
                out.extend_from_slice(b"+global-scope\r\n");
            }
            if function.policy.allow_cross_slot {
                out.extend_from_slice(b"+allow-cross-slot-keys\r\n");
            }
        }
        if code {
            resp::bulk(&mut out, Some(b"library_code"));
            resp::bulk(&mut out, Some(&library.source));
        }
    }
    out
}
