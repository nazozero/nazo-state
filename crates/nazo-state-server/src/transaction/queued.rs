//! EXEC owns the storage commit. Script resources are reserved before
//! acquiring rows, and their staged state is published after commit.
use super::*;
use crate::{scripting, session::Waiters};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) enum Operation {
    Eval,
    Fcall,
    Script(scripting::Control),
    FunctionRead(scripting::FunctionRead),
    FunctionWrite(scripting::FunctionWrite),
}
impl Operation {
    pub(super) fn parse(name: &[u8], args: Args<'_>) -> Option<Self> {
        match name {
            b"EVAL" | b"EVAL_RO" | b"EVALSHA" | b"EVALSHA_RO" => Some(Self::Eval),
            b"FCALL" | b"FCALL_RO" => Some(Self::Fcall),
            b"SCRIPT" => scripting::Control::parse(args).map(Self::Script),
            b"FUNCTION" => scripting::FunctionRead::parse(args)
                .map(Self::FunctionRead)
                .or_else(|| scripting::FunctionWrite::parse(args).map(Self::FunctionWrite)),
            _ => None,
        }
    }
    pub(super) fn arity_error(self, args: Args<'_>) -> Option<&[u8]> {
        let n = args.len();
        match self {
            Self::Eval | Self::Fcall => (n < 3).then(|| args.at(0)),
            Self::Script(c) => c.arity_error(n),
            Self::FunctionRead(c) => c.arity_error(n),
            Self::FunctionWrite(c) => c.arity_error(n),
        }
    }
    pub(super) fn keys(self, args: Args<'_>) -> Args<'_> {
        match self {
            Self::Eval | Self::Fcall => {
                args.range(3..3 + scripting::eval_key_count(args).unwrap_or(0))
            }
            _ => Args::Borrowed(&[]),
        }
    }
}

/// Accumulate the resource requirements once while queuing. Ordinary
/// transactions never scan the queue to plan a script cache or worker.
#[derive(Default)]
pub(super) struct Plan {
    pub(super) routed: bool,
    pub(super) dynamic: bool,
    pub(super) strict: bool,
    pub(super) apply: bool,
    cache_write: Option<bool>,
    needs_owner: bool,
}
impl Plan {
    pub(super) fn include(&mut self, op: Operation) {
        match op {
            Operation::Script(c) => {
                *self.cache_write.get_or_insert(false) |= c.writes();
                self.strict |= c.writes();
            }
            Operation::Eval => {
                self.cache_write.get_or_insert(false);
                self.dynamic = true;
                self.apply = true;
            }
            Operation::FunctionRead(read) => {
                self.apply = true;
                self.needs_owner |= read.needs_owner();
            }
            Operation::FunctionWrite(_) | Operation::Fcall => {
                self.needs_owner = true;
                self.strict |= matches!(op, Operation::FunctionWrite(_));
                self.dynamic = true;
                self.apply = true;
            }
        }
    }
}

pub(super) struct Batch<'a> {
    invocation: io::Result<Option<scripting::Invocation<'a>>>,
    scripts: Option<scripting::ExecCache<'a>>,
    #[cfg(feature = "replication")]
    _apply: Option<std::sync::MutexGuard<'a, ()>>,
    routed: bool,
}

impl<'a> Batch<'a> {
    pub(super) fn prepare(
        transaction: &Transaction,
        db: &impl Engine,
        waiters: &'a Waiters,
        whole_scope: bool,
        owner: &'a mut Option<Arc<scripting::Worker>>,
    ) -> io::Result<Self> {
        // Lazily loading the catalog and reserving its owner must precede
        // storage locks, as for standalone FCALL. Surface a failed admission
        // only if an actual FCALL child runs after WATCH and ACL checks.
        #[cfg(feature = "replication")]
        let _apply = (!crate::replay::replaying() && transaction.extensions.apply)
            .then(|| waiters.follower.lua_apply());
        let plan = &transaction.extensions;
        let calls_function = plan.needs_owner
            && transaction.commands.iter().any(|command| {
                let args = command.args();
                let eligible = match command.keys {
                    Keys::Extension(Operation::FunctionWrite(_)) => true,
                    Keys::Extension(Operation::FunctionRead(read)) => {
                        read.needs_owner() && (whole_scope || crate::acl::current_allowed(args))
                    }
                    Keys::Extension(Operation::Fcall) => {
                        scripting::eval_key_count(args).is_ok()
                            && (whole_scope || crate::acl::current_allowed(args))
                    }
                    _ => false,
                };
                eligible
                    && scripting::unavailable_for_function(waiters, args, plan.routed).is_none()
            });
        let scripts = plan
            .cache_write
            .map(|writes| waiters.scripts.stage(writes))
            .transpose()?;
        let worker = calls_function
            .then(|| waiters.functions.worker(db))
            .transpose();
        let invocation = match worker {
            Ok(worker) => {
                *owner = worker;
                Ok(owner.as_ref().and_then(|worker| worker.reserve().ok()))
            }
            Err(error) => Err(error),
        };
        Ok(Self {
            scripts,
            invocation,
            #[cfg(feature = "replication")]
            _apply,
            routed: plan.routed,
        })
    }

    fn cache(&self) -> &scripting::ExecCache<'a> {
        self.scripts.as_ref().expect("planned script cache")
    }
    pub(super) fn command<'b>(
        &'b self,
        args: Args<'b>,
        selected: u64,
        waiters: &'b Waiters,
        version: RespVersion,
    ) -> scripting::QueuedScript<'b, 'a> {
        scripting::QueuedScript {
            args,
            selected,
            waiters,
            version,
            cluster_routed: self.routed && selected == 0,
            invocation: &self.invocation,
        }
    }

    pub(super) fn control(
        &self,
        command: &Command,
        current: u64,
        waiters: &Waiters,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let args = command.args();
        match command.keys {
            Keys::Extension(Operation::Script(control)) => {
                self.cache().control(control, waiters, args, out)?
            }
            Keys::Extension(Operation::FunctionRead(read)) => {
                read.queued(self.command(args, current, waiters, version), out)?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(super) fn execute<'b>(
        &'b self,
        op: Operation,
        context: scripting::QueuedScript<'b, 'a>,
        staged: Staged<'_, impl Rows>,
        catalog: &mut Option<scripting::CatalogExec<'b>>,
        #[cfg(feature = "search")] search: Option<&crate::search::Scope<'_>>,
        reply: &mut Vec<u8>,
    ) -> io::Result<bool> {
        use crate::database::Database;
        let scripting::QueuedScript {
            args,
            selected,
            waiters,
            ..
        } = context;
        match op {
            Operation::FunctionWrite(write) => {
                return write.queued(&staged, context, catalog, reply);
            }
            Operation::Eval | Operation::Fcall => {}
            Operation::FunctionRead(_) | Operation::Script(_) => {
                unreachable!("handled before staging")
            }
        }
        let scope_policy = crate::pipeline::ScopePolicy {
            declared: Some(crate::pipeline::DeclaredKeys::Queued {
                keys: op.keys(args),
                database: Some(DatabaseId(selected)),
            }),
            database: selected,
        };
        let staged = staged.with_scope_policy(&scope_policy);
        let database = Database::new(&staged, selected).with_waiters(waiters);
        #[cfg(feature = "search")]
        let query = |args: resp::Args<'_>, version: RespVersion, out: &mut Vec<u8>| {
            search.expect("planned search scope").run(
                &staged,
                DatabaseId(selected),
                args,
                version,
                out,
            )
        };
        #[cfg(feature = "search")]
        let query: Option<&crate::scripting::ScriptQuery<'_>> = Some(&query);
        #[cfg(not(feature = "search"))]
        let query = None;
        #[cfg(feature = "replication")]
        let effects = crate::replication::effects::Command::capture(&database, selected, args);
        if matches!(op, Operation::Fcall) {
            scripting::queued_fcall(&database, context, reply, query)?;
        } else {
            scripting::queued_eval(&database, self.cache().view(), context, reply, query)?;
        }
        #[cfg(feature = "replication")]
        if let Some(effects) = effects {
            return effects.finish_staged_script(&database);
        }

        Ok(false)
    }
    pub(super) fn publish(&mut self) -> io::Result<()> {
        if let Some(scripts) = self.scripts.take() {
            scripts.publish()?;
        }
        Ok(())
    }
}
