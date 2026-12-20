//! Transaction-local control state. Keyspace commit precedes configuration
//! publication; the shared control guard prevents gossip from observing drafts.
use super::{Cluster, State, bus};
use crate::replication::follower::RoleView;
use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    net::SocketAddr,
    ops::Deref,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

thread_local! {
    static CURRENT: RefCell<Option<Rc<Context>>> = const { RefCell::new(None) };
}

pub(super) struct Context {
    owner: usize,
    state: Mutex<State>,
    dirty: Cell<bool>,
    role: RefCell<RoleView>,
    effects: RefCell<Vec<Effect>>,
}

fn current(cluster: &Cluster) -> Option<Rc<Context>> {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .filter(|scope| scope.owner == std::ptr::from_ref(cluster) as usize)
            .cloned()
    })
}

pub(super) enum StateSource<'a> {
    Shared(&'a Mutex<State>),
    Scoped(Rc<Context>),
}
impl Deref for StateSource<'_> {
    type Target = Mutex<State>;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Shared(state) => state,
            Self::Scoped(scope) => &scope.state,
        }
    }
}

pub(super) enum Effect {
    Configure(Option<SocketAddr>),
    Forget(String),
    Reset,
    Broadcast {
        kind: u16,
        payload: Vec<u8>,
        force: bool,
    },
    ManualStart(SocketAddr),
    Publish {
        channel: Vec<u8>,
        payload: Vec<u8>,
        shard: bool,
    },
}

pub(crate) struct Pending<'a> {
    cluster: &'a Cluster,
    control: Option<MutexGuard<'a, State>>,
    scope: Rc<Context>,
    previous: Option<Rc<Context>>,
    installed: bool,
    prepared: Option<PreparedConfig>,
}

impl<'a> Pending<'a> {
    /// Call only after acquiring the storage scope. Capture `role` beforehand:
    /// follower configuration can wait for an active storage expiry cycle.
    pub(crate) fn begin(cluster: &'a Cluster, role: RoleView) -> io::Result<Self> {
        let control = cluster.state.lock().unwrap();
        control.check_persistence()?;
        let scope = Rc::new(Context {
            owner: std::ptr::from_ref(cluster) as usize,
            state: Mutex::new(control.clone()),
            dirty: Cell::new(false),
            role: RefCell::new(role),
            effects: RefCell::new(Vec::new()),
        });
        let previous = CURRENT.with(|current| current.replace(Some(scope.clone())));
        Ok(Self {
            cluster,
            control: Some(control),
            scope,
            previous,
            installed: true,
            prepared: None,
        })
    }

    /// Prepare a private, synchronized image before submitting keyspace edits.
    /// The live configuration path still contains the previous committed state.
    pub(crate) fn prepare(&mut self) -> io::Result<()> {
        if self.scope.dirty.get() {
            self.prepared = Some(PreparedConfig::new(
                &self.cluster.file,
                &self.scope.state.lock().unwrap(),
            )?);
        }
        Ok(())
    }

    fn detach(&mut self) {
        if self.installed {
            CURRENT.with(|current| {
                current.replace(self.previous.take());
            });
            self.installed = false;
        }
    }

    /// Publish routing after the native commit, then release control before
    /// another pending component may acquire storage or replication history.
    pub(crate) fn publish(mut self, db: &impl super::Engine) -> io::Result<Published<'a>> {
        self.detach();
        // A durable RESET must not expose the new primary identity while
        // the old replica's keys could still return after WAL recovery.
        let result = self.prepared.as_mut().map_or(Ok(()), |prepared| {
            if self
                .scope
                .effects
                .borrow()
                .iter()
                .any(|effect| matches!(effect, Effect::Reset))
            {
                db.barrier()?;
            }
            prepared.publish()
        });
        if let Err(error) = result {
            // Keyspace edits have committed. Any failure to publish the
            // corresponding routing state requires a fail-closed restart.
            self.control.as_mut().unwrap().fenced = true;
            return Err(error);
        }
        **self.control.as_mut().unwrap() = self.scope.state.lock().unwrap().clone();
        drop(self.control.take());
        let effects = std::mem::take(&mut *self.scope.effects.borrow_mut());
        Ok(Published {
            cluster: self.cluster,
            effects,
            finished: false,
        })
    }
}

/// Keep transport effects private until all post-WAL publishers succeed. If
/// another publisher fails, dropping this guard fences the published routing
/// instead of exposing a partially finalized transaction to later commands.
pub(crate) struct Published<'a> {
    cluster: &'a Cluster,
    effects: Vec<Effect>,
    finished: bool,
}
impl Published<'_> {
    pub(crate) fn finish(mut self) -> io::Result<()> {
        for effect in std::mem::take(&mut self.effects) {
            match effect {
                Effect::Forget(id) => self.cluster.links.disconnect(Some(&id)),
                Effect::Reset => self.cluster.links.disconnect(None),
                Effect::Configure(target) => self.cluster.follower.configure(target)?,
                Effect::Broadcast {
                    kind,
                    payload,
                    force,
                } => {
                    bus::broadcast(self.cluster, kind, &payload, force)?;
                }
                Effect::ManualStart(target) => bus::manual_start(self.cluster, target),
                Effect::Publish {
                    channel,
                    payload,
                    shard,
                } => {
                    bus::publish(self.cluster, &channel, &payload, shard)?;
                }
            }
        }
        self.finished = true;
        Ok(())
    }
}
impl Drop for Published<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.cluster.state.lock().unwrap().fenced = true;
        }
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.detach();
        drop(self.prepared.take());
        drop(self.control.take());
    }
}

impl Cluster {
    /// Only metadata helpers consult the draft.
    /// The ordinary TCP routing path continues to use `state` directly.
    pub(super) fn state_source(&self) -> StateSource<'_> {
        match current(self) {
            Some(scope) => StateSource::Scoped(scope),
            None => StateSource::Shared(&self.state),
        }
    }
    pub(super) fn defer_save(&self) -> bool {
        if let Some(scope) = current(self) {
            scope.dirty.set(true);
            true
        } else {
            false
        }
    }
    pub(super) fn defer_effect(&self, effect: impl FnOnce() -> Effect) -> bool {
        if let Some(scope) = current(self) {
            scope.effects.borrow_mut().push(effect());
            true
        } else {
            false
        }
    }
    pub(super) fn configure_follower(&self, target: Option<SocketAddr>) -> io::Result<()> {
        if let Some(scope) = current(self) {
            self.follower.check_target(target)?;
            if scope.role.borrow().upstream() != target {
                scope.role.borrow_mut().configure(target);
                scope.effects.borrow_mut().push(Effect::Configure(target));
            }
            Ok(())
        } else {
            self.follower.configure(target)
        }
    }
    pub(super) fn scoped_offset(&self) -> Option<i64> {
        current(self).map(|scope| {
            let role = scope.role.borrow();
            if role.upstream().is_some() {
                role.offset()
            } else {
                self.primary.offset()
            }
        })
    }
    pub(crate) fn scoped_role(&self, out: &mut Vec<u8>) -> bool {
        if let Some(scope) = current(self) {
            let role = scope.role.borrow();
            if role.upstream().is_some() {
                role.write(out);
            } else {
                self.primary.role(out);
            }
            true
        } else {
            false
        }
    }
    pub(crate) fn scoped_replication_info(&self) -> Option<String> {
        // Even an unchanged role must use the snapshot captured before the
        // storage scope: live follower configuration holds its state mutex
        // while waiting for expiry work that can itself need storage guards.
        current(self).map(|scope| {
            scope
                .role
                .borrow()
                .info()
                .unwrap_or_else(|| self.primary.info())
        })
    }
}

pub(super) struct PreparedConfig {
    temporary: PathBuf,
    target: PathBuf,
    pub(super) renamed: bool,
}
impl PreparedConfig {
    pub(super) fn new(target: &Path, state: &State) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut temporary = target.to_owned();
        temporary.set_extension(format!(
            "pending-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let pending = Self {
            temporary,
            target: target.to_owned(),
            renamed: false,
        };
        let nodes = state
            .nodes()
            .map(|node| {
                let slots = (0..16384)
                    .filter(|slot| super::owns(node, *slot))
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "id": node.id,
                    "shard_id": node.shard_id,
                    "address": node.address.to_string(),
                    "bus": node.bus,
                    "epoch": node.epoch,
                    "master": node.master,
                    "slots": slots
                })
            })
            .collect::<Vec<_>>();
        let value = serde_json::json!({
            "self": state.own.id,
            "epoch": state.epoch,
            "voted_epoch": state.voted_epoch,
            "forgotten": state.forgotten,
            "released_task": state.released_task,
            "nodes": nodes
        });
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pending.temporary)?;
        serde_json::to_writer(&mut file, &value).map_err(io::Error::other)?;
        file.flush()?;
        file.sync_all()?;
        Ok(pending)
    }
    pub(super) fn publish(&mut self) -> io::Result<()> {
        std::fs::rename(&self.temporary, &self.target)?;
        self.renamed = true;
        #[cfg(unix)]
        std::fs::File::open(
            self.target
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
        Ok(())
    }
}
impl Drop for PreparedConfig {
    fn drop(&mut self) {
        if !self.renamed {
            let _ = std::fs::remove_file(&self.temporary);
        }
    }
}
