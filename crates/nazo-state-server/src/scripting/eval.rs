//! Prepare the VM before acquiring storage and run it inside the selected scope.
use super::{
    Cache, QueuedScript, ScriptQuery, ScriptReplica, append_runtime_error,
    cache::ScriptId,
    check_queued_keys, cjson, eval_read_only,
    host::{ScriptExecution, execute_nested_with},
    interrupt, is_evalsha, ldb, normalize_keys, replies, runtime_error_message, scope_proof,
    script_error, script_key_count, unavailable_for_queued_eval,
    vm::{MAX_ARGUMENTS, Script, invalid},
};
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
use std::{io, sync::Arc};

pub(super) fn dispatch(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    version: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let _admission = waiters.scripts.admit()?;
    let Some(eval) = Eval::prepare(&waiters.scripts, a, out, waiters.cluster_mode())? else {
        return Ok(());
    };
    let reply = crate::transaction::script_rows(
        db,
        database,
        waiters,
        &eval.keys,
        eval.script.policy.global_scope,
        |store, query| {
            eval.run(
                &waiters.scripts,
                &waiters.scripts.interrupt,
                ScriptReplica::capture(waiters),
                &store,
                version,
                query,
            )
        },
    )?;
    out.extend_from_slice(&reply);
    eval.script.recycle();
    Ok(())
}

struct Eval<'a> {
    id: ScriptId,
    keys: Vec<&'a [u8]>,
    script: Script,
    json_config: cjson::Config,
    cached_source: Option<Arc<[u8]>>,
    read_only: bool,
}

impl<'a> Eval<'a> {
    fn prepare(
        cache: &Cache,
        a: Args<'a>,
        out: &mut Vec<u8>,
        in_cluster: bool,
    ) -> io::Result<Option<Self>> {
        let verb = a.at(0);
        let Some(count) = script_key_count(a, out) else {
            return Ok(None);
        };
        if a.len() - 3 > MAX_ARGUMENTS {
            resp::error(out, "-ERR too many script arguments");
            return Ok(None);
        }
        let (cached, json_config) = {
            let scripts = cache.lock()?;
            let cached = if is_evalsha(verb) {
                let Some((id, entry)) = scripts.find(a.at(1)) else {
                    resp::error(out, "-NOSCRIPT No matching script. Please use EVAL.");
                    return Ok(None);
                };
                Some((id, entry.source.clone()))
            } else {
                None
            };
            (cached, scripts.json_config.clone())
        };
        let source = cached.as_ref().map_or(a.at(1), |(_, s)| s.as_ref());
        let mut keys: Vec<_> = a.tail(3).take(count).collect();
        let argv: Vec<_> = a.tail(3 + count).collect();
        let direct_call = ldb::current().is_none() && scope_proof::fixed_call(source, &keys, &argv);
        let owner = direct_call.then(|| cache.direct_owner.get_or_init(|| Arc::new(())));
        let script = match Script::compile_for(source, &keys, &argv, direct_call, owner) {
            Ok(script) => script,
            Err(error) => {
                script_error(out, &error);
                return Ok(None);
            }
        };
        if let Some(reason) = script.policy.cluster_rejection(in_cluster) {
            resp::error(out, &format!("-ERR {reason}"));
            return Ok(None);
        }
        let read_only_verb = eval_read_only(verb);
        if read_only_verb && script.policy.declared && !script.policy.no_writes {
            resp::error(
                out,
                "-ERR Can not execute a script with write flag using *_ro command.",
            );
            return Ok(None);
        }
        if script.policy.denies_oom() && crate::memory_controls::Pressure::script_oom() {
            resp::error(
                out,
                "-OOM command not allowed when used memory > 'maxmemory'.",
            );
            return Ok(None);
        }
        let (id, cached_source) = match cached {
            Some((id, source)) => (id, Some(source)),
            None => (cache.record_eval(source)?, None),
        };
        let read_only = read_only_verb || script.policy.no_writes;
        normalize_keys(&mut keys);
        Ok(Some(Self {
            id,
            keys,
            script,
            json_config,
            cached_source,
            read_only,
        }))
    }

    fn run(
        &self,
        cache: &Cache,
        registry: &interrupt::Registry,
        replica: ScriptReplica,
        store: &impl Engine,
        version: RespVersion,
        query: Option<&ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>> {
        if let Some(reason) = replica.reject(self.script.policy, self.read_only) {
            let mut reply = Vec::new();
            resp::error(&mut reply, reason);
            return Ok(reply);
        }
        let Some(active) = registry.begin(interrupt::Kind::Eval) else {
            let mut reply = Vec::new();
            resp::error(&mut reply, interrupt::BUSY);
            return Ok(reply);
        };
        if let Some(source) = &self.cached_source {
            cache.lock()?.refresh(self.id, Some(source));
        }
        let mut reply = Vec::new();
        let mut host_error = None;
        let deny_oom =
            !self.script.policy.allow_oom && crate::memory_controls::Pressure::script_oom();
        let result = self.script.run_controlled(
            active.token(),
            self.json_config.clone(),
            |lua, args, inner| {
                if host_error.is_some() {
                    return Err(invalid("script storage error"));
                }
                let response = execute_nested_with(
                    store,
                    args,
                    ScriptExecution {
                        keys: &self.keys,
                        read_only: self.read_only,
                        deny_oom,
                        replica,
                        inner,
                        turn: active.token(),
                        query,
                    },
                    |read, _| replies::read_to_lua(lua, read, inner),
                    |reply| reply.into_lua(lua, inner),
                );
                match response {
                    Ok(reply) => reply.map_err(invalid)?,
                    Err(error) => {
                        host_error = Some(error);
                        Err(invalid("script storage error"))
                    }
                }
            },
            |value, inner| replies::write(&mut reply, version, inner, value),
        );
        let killed = active.finished_cancelled();
        if let Some(error) = host_error {
            return Err(error);
        }
        if killed {
            reply.clear();
            resp::error(&mut reply, interrupt::KILLED);
            return Ok(reply);
        }
        if ldb::current().is_some_and(|driver| driver.aborted()) {
            reply.clear();
            resp::error(&mut reply, "-ERR Lua debugging aborted");
            return Ok(reply);
        }
        if result.is_ok() {
            self.script.mark_reusable();
        }
        if let Err(error) = result {
            reply.clear();
            let message = runtime_error_message(&error, "user_script", &self.id);
            append_runtime_error(&mut reply, &message);
        }
        Ok(reply)
    }
}

/// Run inside the existing EXEC commit, using the current staged database.
pub(crate) fn queued_eval(
    store: &impl Engine,
    cache: &Cache,
    context: QueuedScript<'_, '_>,
    out: &mut Vec<u8>,
    query: Option<&ScriptQuery<'_>>,
) -> io::Result<()> {
    let QueuedScript {
        args: a,
        waiters,
        cluster_routed,
        version,
        ..
    } = context;
    if let Some(reason) = unavailable_for_queued_eval(waiters, cluster_routed) {
        resp::error(out, reason);
        return Ok(());
    }
    let Some(eval) = Eval::prepare(cache, a, out, waiters.cluster_mode())? else {
        return Ok(());
    };
    if check_queued_keys(store, &eval.keys, out) {
        out.extend_from_slice(&eval.run(
            cache,
            &waiters.scripts.interrupt,
            ScriptReplica::capture(waiters),
            store,
            version,
            query,
        )?);
        eval.script.recycle();
    }
    Ok(())
}
