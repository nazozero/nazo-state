use super::*;
/// Run the script against the same declared-row staging used by EXEC. Script
/// errors are response bytes, not commit errors: successful writes survive.
pub(crate) fn script_rows(
    db: &impl Engine,
    database: u64,
    waiters: &crate::session::Waiters,
    keys: &[&[u8]],
    global_scope: bool,
    run: impl FnOnce(
        crate::engine::DynEngineRef<'_>,
        Option<&crate::scripting::ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    use crate::scripting::KeyRejection;

    // Declared keys reserve rows. Only commands executed by the VM should
    // count as accesses, just as they do inside EXEC.
    let _capture = nazo_state::AccessSnapshot::enter();
    let mut run = Some(run);
    let publications = crate::pubsub::Pending::script(waiters);
    let at = db.command_time();
    #[cfg(feature = "replication")]
    let mut images = (waiters.primary.active() && crate::replication::effects::collecting())
        .then(crate::replication::effects::ScriptImages::default);
    let result = DatabaseId(database).with_keys(keys, |physical| {
        let _tracking = crate::client::tracking::atomic();
        // Search commands can be computed at runtime. An empty catalog keeps
        // the fixed-key path; a live catalog needs the established scope.
        #[cfg(feature = "search")]
        let indexed = crate::search::script_catalog_present(db);
        #[cfg(not(feature = "search"))]
        let indexed = false;
        let fixed = (!indexed && !global_scope && !keys.is_empty()).then(|| {
            waiters.deferred.reserve_rows(waiters, db, Some(physical));
            db.commit_lookup(physical, |original, expired| {
                // Recheck before executing the VM, never retry a script after effects.
                #[cfg(feature = "search")]
                if crate::search::script_catalog_present(db) {
                    return Err(io::Error::other(KeyRejection::Indexed));
                }
                if physical.iter().any(|key| db.search_matches(key)) {
                    return Err(io::Error::other(KeyRejection::Indexed));
                }
                let mut rows = AtomicRows::new(original, at)
                    .with_observed_expiry(expired)
                    .with_tracking(keys);
                let scope_policy = crate::pipeline::ScopePolicy {
                    declared: None,
                    database,
                };
                let staged = Staged::new(keys, &mut rows)
                    .with_transaction_config(db, waiters)
                    .with_publications(&publications)
                    .with_scope_policy(&scope_policy);
                let reply = run.take().expect("script runs once")(
                    crate::engine::DynEngineRef(&staged),
                    None,
                )?;
                if crate::scripting::ldb::discard_writes() {
                    return Ok((
                        (0..original.len()).map(|_| Change::Keep.into()).collect(),
                        (reply, Vec::new(), false),
                    ));
                }
                #[cfg(feature = "replication")]
                if !publications.can_publish_script_scope() {
                    return Err(io::Error::other(KeyRejection::ReplicationBudget));
                }
                #[cfg(feature = "replication")]
                if let Some(images) = &mut images {
                    rows.capture_script_images(
                        images,
                        physical
                            .iter()
                            .copied()
                            .enumerate()
                            .map(|(index, key)| (key, index)),
                    )?;
                }
                let wakes = rows
                    .list_pushes
                    .iter()
                    .map(|&index| physical[index].to_vec())
                    .collect();
                Ok((rows.finish_edits(), (reply, wakes, true)))
            })
        });
        if run.is_some()
            && fixed.as_ref().is_none_or(|attempt| {
                attempt.as_ref().is_err_and(|error| {
                    matches!(
                        error
                            .get_ref()
                            .and_then(|cause| cause.downcast_ref::<KeyRejection>()),
                        Some(KeyRejection::Indexed)
                    )
                })
            })
        {
            waiters.deferred.reserve_rows(waiters, db, None);
            return scope::run_scoped_script(
                db,
                database,
                waiters,
                (keys, physical),
                &publications,
                run.take().expect("script has not run"),
                #[cfg(feature = "replication")]
                images.as_mut(),
            );
        }
        fixed.expect("indexed scope returned before the fixed-row result")
    });
    // Reject inside the commit callback to abort the staged operation. Only
    // explicit script admission and replication budget errors become ordinary
    // replies after leaving storage.
    match result {
        Ok((reply, mut pushes, published)) => {
            #[cfg(feature = "replication")]
            if published && let Some(images) = images {
                images.committed();
            }
            if published {
                publications.commit()?;
            }
            pushes.sort_unstable();
            pushes.dedup();
            for physical in pushes {
                let (database, key) = crate::database::unpack(&physical)?;
                waiters.lists.pushed(DatabaseId(database), key);
            }
            Ok(reply)
        }
        Err(error) => {
            let Some(rejection) = error
                .get_ref()
                .and_then(|error| error.downcast_ref::<KeyRejection>())
            else {
                return Err(error);
            };
            let mut reply = Vec::new();
            rejection.reply(&mut reply);
            Ok(reply)
        }
    }
}

pub(crate) fn script_requires_scope(args: Args<'_>) -> bool {
    let mut word = [0; 32];
    let Some(name) = crate::engine::command_word(args.at(0), &mut word) else {
        return true;
    };
    if name == b"MOVE"
        || (name == b"COPY"
            && args
                .tail(3)
                .any(|argument| argument.eq_ignore_ascii_case(b"DB")))
    {
        return true;
    }
    match plan_word(
        args,
        name,
        &mut false,
        crate::commands::metadata::resolve(args).map(|(_, row)| row),
    ) {
        Err(_) | Ok(Keys::Scope | Keys::Extension(_)) => true,
        #[cfg(feature = "search")]
        Ok(Keys::DocumentQuery) => true,
        _ => false,
    }
}

pub(crate) fn script_scope_supports(
    args: Args<'_>,
    name: &[u8],
    metadata: &crate::commands::metadata::Metadata,
) -> bool {
    // Admission shares the EXEC planner. Queueable connection and control
    // operations cannot run inside a nested command.
    let mut scriptable = false;
    let Ok(keys) = plan_word(args, name, &mut scriptable, Some(metadata)) else {
        return false;
    };
    #[cfg(feature = "search")]
    if matches!(keys, Keys::DocumentQuery) {
        return true;
    }
    scriptable
        || matches!(
            keys,
            Keys::Stateless
                | Keys::Metadata
                | Keys::ReadBytes
                | Keys::Remove
                | Keys::Deadline
                | Keys::Range(_)
                | Keys::Store { .. }
        )
}
