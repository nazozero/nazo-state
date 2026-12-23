//! Acquire cache admission before storage locks; publish only after EXEC commits.
use std::{
    cell::RefCell,
    io,
    sync::{Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

use super::{Cache, Scripts, retire_scripts};
use crate::resp::Args;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Exists,
    Load,
    Flush,
}

impl Control {
    pub(crate) fn parse(args: Args<'_>) -> Option<Self> {
        if !args.at(0).eq_ignore_ascii_case(b"SCRIPT") {
            return None;
        }
        let sub = args.get(1)?;
        if sub.eq_ignore_ascii_case(b"EXISTS") {
            Some(Self::Exists)
        } else if sub.eq_ignore_ascii_case(b"LOAD") {
            Some(Self::Load)
        } else if sub.eq_ignore_ascii_case(b"FLUSH") {
            Some(Self::Flush)
        } else {
            None
        }
    }

    // FLUSH validates its optional mode at execution, like Redis.
    pub(crate) fn arity_error(self, n: usize) -> Option<&'static [u8]> {
        match self {
            Self::Exists if n < 3 => Some(b"script|exists"),
            Self::Load if n != 3 => Some(b"script|load"),
            _ => None,
        }
    }

    pub(crate) fn writes(self) -> bool {
        self != Self::Exists
    }
}

pub(crate) enum ExecCache<'a> {
    Shared {
        live: &'a Cache,
        _guard: RwLockReadGuard<'a, ()>,
    },
    Staged(Box<Staged<'a>>),
}

pub(crate) struct Staged<'a> {
    live: &'a Cache,
    _guard: RwLockWriteGuard<'a, ()>,
    shadow: Cache,
    retired: RefCell<Vec<(Scripts, bool)>>,
}

impl Cache {
    pub(super) fn admit(&self) -> io::Result<RwLockReadGuard<'_, ()>> {
        self.admission
            .read()
            .map_err(|_| io::Error::other("script cache admission poisoned"))
    }

    pub(crate) fn stage(&self, writes: bool) -> io::Result<ExecCache<'_>> {
        if !writes {
            return Ok(ExecCache::Shared {
                live: self,
                _guard: self.admit()?,
            });
        }
        let guard = self
            .admission
            .write()
            .map_err(|_| io::Error::other("script cache admission poisoned"))?;
        let scripts = self.lock()?;
        let shadow = Cache {
            direct_owner: Default::default(),
            admission: RwLock::default(),
            interrupt: Default::default(),
            state: Mutex::new(Scripts {
                entries: scripts.entries.clone(),
                recent: scripts.recent.clone(),
                clock: scripts.clock,
                json_config: scripts.json_config.snapshot()?,
            }),
        };
        Ok(ExecCache::Staged(Box::new(Staged {
            live: self,
            _guard: guard,
            shadow,
            retired: RefCell::default(),
        })))
    }
}

impl ExecCache<'_> {
    pub(crate) fn view(&self) -> &Cache {
        match self {
            Self::Shared { live, .. } => live,
            Self::Staged(tx) => &tx.shadow,
        }
    }

    pub(crate) fn control(
        &self,
        control: Control,
        waiters: &crate::session::Waiters,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if control.writes()
            && let Some(reason) = super::unavailable(waiters)
        {
            crate::resp::error(out, reason);
            return Ok(());
        }
        self.view().command(args, out, |scripts, asynchronous| {
            let Self::Staged(tx) = self else {
                unreachable!("cache mutation needs exclusive EXEC admission");
            };
            tx.retired.borrow_mut().push((scripts, asynchronous));
        })
    }

    pub(crate) fn publish(self, db: &impl crate::engine::Engine) -> io::Result<()> {
        let Self::Staged(tx) = self else {
            return Ok(());
        };
        // A publish-first persistent turn may already have admitted a WAL
        // ticket but not received its Write/Sync acknowledgement. Keep the
        // script cache private until that specific cut succeeds.
        db.confirm_current_write()?;
        let Staged {
            live,
            _guard,
            shadow,
            retired,
        } = *tx;
        let shadow = shadow
            .state
            .into_inner()
            .map_err(|_| io::Error::other("staged script cache poisoned"))?;
        let previous = std::mem::replace(&mut *live.lock()?, shadow);
        let retired = retired.into_inner();
        let asynchronous = retired
            .first()
            .is_some_and(|(_, asynchronous)| *asynchronous);
        drop(_guard);
        // No worker creation or bulk retirement while store locks are held.
        reclaim(previous, asynchronous);
        for (scripts, asynchronous) in retired {
            reclaim(scripts, asynchronous);
        }
        Ok(())
    }
}

pub(super) fn reclaim(scripts: Scripts, asynchronous: bool) {
    if asynchronous {
        retire_scripts(scripts);
    } else {
        drop(scripts);
    }
}
