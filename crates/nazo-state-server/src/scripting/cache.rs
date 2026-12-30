//! Script admission and eviction. Explicit loads and EVAL have separate budgets.
mod transaction;
use super::{cjson, interrupt, scope_proof, script_error, vm::Script};
use crate::resp::{self, Args};
use sha1::{Digest as _, Sha1};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, Mutex, OnceLock, RwLock, mpsc},
};
pub(crate) use transaction::{Control, ExecCache};

const MAX_LOADED: usize = 128;
const MAX_EVAL: usize = 500;
pub(super) type ScriptId = [u8; 40];

#[derive(Clone)]
pub(super) struct CachedScript {
    pub(super) source: Arc<[u8]>,
    bounded_read: Option<scope_proof::ReadProof>,
    // No recency for explicitly loaded scripts.
    rank: Option<u128>,
}

#[derive(Default)]
pub(super) struct Scripts {
    pub(super) json_config: cjson::Config,
    entries: BTreeMap<ScriptId, CachedScript>,
    recent: BTreeSet<(u128, ScriptId)>,
    clock: u128,
}

impl CachedScript {
    fn new(source: &[u8], rank: Option<u128>) -> Self {
        Self {
            source: source.into(),
            bounded_read: scope_proof::ReadProof::parse(source),
            rank,
        }
    }
}

impl Scripts {
    pub(super) fn find(&self, digest: &[u8]) -> Option<(ScriptId, &CachedScript)> {
        let mut id: ScriptId = digest.try_into().ok()?;
        id.make_ascii_lowercase();
        Some((id, self.entries.get(&id)?))
    }

    pub(super) fn refresh(&mut self, id: ScriptId, expected: Option<&Arc<[u8]>>) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if expected.is_some_and(|source| !Arc::ptr_eq(source, &entry.source)) {
            return false;
        }
        if let Some(rank) = &mut entry.rank {
            self.recent.remove(&(*rank, id));
            self.clock += 1;
            *rank = self.clock;
            self.recent.insert((*rank, id));
        }
        true
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    admission: RwLock<()>,
    pub(crate) interrupt: interrupt::Registry,
    state: Mutex<Scripts>,
    pub(super) direct_owner: OnceLock<Arc<()>>,
}

fn retire_scripts(scripts: Scripts) {
    if scripts.entries.is_empty() {
        return;
    }
    // One process-wide reclaimer, initialized only by an async flush.
    // If it cannot keep up, release the bounded map on this thread,
    // never while holding the cache mutex and never grow a backlog.
    static RECLAIMER: OnceLock<Option<mpsc::SyncSender<Scripts>>> = OnceLock::new();
    let reclaimer = RECLAIMER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("nazo-script-reclaim".into())
            .spawn(move || {
                while let Ok(scripts) = rx.recv() {
                    drop(scripts);
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(reclaimer) = reclaimer {
        let _ = reclaimer.try_send(scripts);
    }
}

pub(super) fn digest(source: &[u8]) -> [u8; 40] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut digest = [0; 40];
    for (encoded, byte) in digest
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(Sha1::digest(source))
    {
        encoded[0] = HEX[(byte >> 4) as usize];
        encoded[1] = HEX[(byte & 15) as usize];
    }
    digest
}

impl Cache {
    pub(super) fn read_proof(&self, digest: &[u8]) -> Option<scope_proof::ReadProof> {
        self.state.try_lock().ok()?.find(digest)?.1.bounded_read
    }

    pub(super) fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Scripts>> {
        self.state
            .lock()
            .map_err(|_| io::Error::other("script cache lock poisoned"))
    }

    fn load(&self, source: &[u8]) -> io::Result<Option<ScriptId>> {
        let id = digest(source);
        let mut scripts = self.lock()?;
        let full = scripts.entries.len() - scripts.recent.len() >= MAX_LOADED;
        if let std::collections::btree_map::Entry::Vacant(slot) = scripts.entries.entry(id) {
            if full {
                return Ok(None);
            }
            slot.insert(CachedScript::new(source, None));
        }
        Ok(Some(id))
    }

    pub(super) fn record_eval(&self, source: &[u8]) -> io::Result<ScriptId> {
        let id = digest(source);
        let mut scripts = self.lock()?;
        if scripts.refresh(id, None) {
            return Ok(id);
        }
        let retired = if scripts.recent.len() == MAX_EVAL {
            let (_, oldest) = scripts.recent.pop_first().expect("full script LRU");
            scripts.entries.remove(&oldest)
        } else {
            None
        };
        scripts.clock += 1;
        let rank = scripts.clock;
        scripts.recent.insert((rank, id));
        scripts
            .entries
            .insert(id, CachedScript::new(source, Some(rank)));
        drop(scripts);
        drop(retired);
        Ok(id)
    }

    fn exists(&self, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let scripts = self.lock()?;
        resp::array(out, a.len() - 2);
        for digest in a.tail(2) {
            let exists = scripts.find(digest).is_some();
            resp::int(out, i64::from(exists));
        }
        Ok(())
    }

    pub(super) fn dispatch(&self, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let _admission = self.admit()?;
        let control = super::resolve_control(a, Control::from_lookup);
        if let Some((control, row)) = control
            && !row.accepts_arity(a.len())
        {
            if control == Control::Exists {
                resp::wrong_arity(out, row.lookup.as_bytes());
            } else {
                resp::error(out, "-ERR invalid SCRIPT subcommand or arguments");
            }
            return Ok(());
        }
        self.command(
            a,
            out,
            control.map(|(control, _)| control),
            transaction::reclaim,
        )
    }

    fn command(
        &self,
        a: Args<'_>,
        out: &mut Vec<u8>,
        control: Option<Control>,
        reclaim: impl FnOnce(Scripts, bool),
    ) -> io::Result<()> {
        let sub = a.get(1).unwrap_or_default();
        if sub.eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
            resp::help(
                out,
                &[
                    "SCRIPT <subcommand> [<arg> ...]. Subcommands are:",
                    "EXISTS <sha1> [<sha1> ...]",
                    "    Check which digests are present in the script cache.",
                    "FLUSH [SYNC|ASYNC]",
                    "    Remove cached scripts; defaults to synchronous reclamation.",
                    "LOAD <script>",
                    "    Cache a script without executing it.",
                    "KILL",
                    "    Cancel an executing script before it writes.",
                    "DEBUG NO",
                    "    Leave interactive debugging disabled.",
                    "HELP",
                    "    Print this help.",
                ],
            );
        } else if sub.eq_ignore_ascii_case(b"DEBUG") && a.len() == 3 {
            let mode = a.at(2);
            if mode.eq_ignore_ascii_case(b"NO") {
                out.extend_from_slice(resp::OK);
            } else if mode.eq_ignore_ascii_case(b"YES") || mode.eq_ignore_ascii_case(b"SYNC") {
                resp::error(out, "-ERR interactive Lua debugging is not supported");
            } else {
                resp::error(out, "-ERR Use SCRIPT DEBUG YES/SYNC/NO");
            }
        } else if let Some(control) = control {
            match control {
                Control::Load => match Script::compile(a.at(2), &[], &[]) {
                    Ok(_) => {
                        if let Some(id) = self.load(a.at(2))? {
                            resp::bulk(out, Some(&id));
                        } else {
                            resp::error(out, "-ERR explicitly loaded script cache is full");
                        }
                    }
                    Err(error) => script_error(out, &error),
                },
                Control::Exists => self.exists(a, out)?,
                Control::Flush => {
                    let asynchronous = match a.len() {
                        2 => false,
                        3 if a.at(2).eq_ignore_ascii_case(b"SYNC") => false,
                        3 if a.at(2).eq_ignore_ascii_case(b"ASYNC") => true,
                        _ => {
                            resp::error(out, "-ERR SCRIPT FLUSH only support SYNC|ASYNC option");
                            return Ok(());
                        }
                    };
                    let retired = std::mem::take(&mut *self.lock()?);
                    reclaim(retired, asynchronous);
                    out.extend_from_slice(resp::OK);
                }
            }
        } else {
            resp::error(out, "-ERR invalid SCRIPT subcommand or arguments");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/cache.rs"]
mod tests;
