use super::{AtomicRows, Keys, Transaction, Watches, client_control};
use crate::{
    blocking_list::Operation,
    database::Database,
    engine::Engine,
    pipeline::{Rows, Staged},
    resp,
    resp_codec::RespVersion,
    session::Waiters,
};
use nazo_state::{Change, DatabaseId, EntryRef, TransactionEdit, TransactionRead};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
    time::Instant,
};

pub(crate) type ScopeEdits = Vec<(Vec<u8>, TransactionEdit)>;

#[cfg(all(test, not(feature = "search")))]
#[path = "../../tests/unit/transaction/scope/opaque_tests.rs"]
mod opaque_tests;

/// A transaction owns only keys and changed values. Untouched values remain borrowed
/// under the storage scope.
pub(crate) struct ScopeRows<'a> {
    read: &'a dyn TransactionRead,
    indexes: BTreeMap<Vec<u8>, usize>,
    expired: BTreeSet<usize>,
    #[cfg(all(feature = "lua", feature = "replication"))]
    script_transfers: BTreeSet<Vec<u8>>,
    rows: AtomicRows<'a>,
}

impl super::Command {
    #[allow(clippy::too_many_arguments)]
    fn execute_in_scope(
        &self,
        staged: &impl Engine,
        waiters: &Waiters,
        selected: u64,
        version: RespVersion,
        connection: &mut crate::session::controls::Controls<'_>,
        imported: Option<&mut crate::himport::Fieldsets>,
        search: Option<&crate::search::Scope<'_>>,
        reply: &mut Vec<u8>,
        reply_start: usize,
    ) -> io::Result<()> {
        let args = self.args();
        let database = Database::new(staged, selected).with_waiters(waiters);
        if connection.command(staged, selected, waiters, args, reply)? {
            return Ok(());
        }
        if args.at(0).eq_ignore_ascii_case(b"INFO") {
            crate::session::info::run(staged, waiters, args, version, reply)?;
        } else if args.at(0).eq_ignore_ascii_case(b"ROLE") {
            let clustered = {
                #[cfg(feature = "cluster")]
                {
                    waiters
                        .cluster
                        .as_ref()
                        .is_some_and(|cluster| cluster.scoped_role(reply))
                }
                #[cfg(not(feature = "cluster"))]
                {
                    false
                }
            };
            if !clustered {
                waiters.role(args, reply);
            }
        } else if matches!(self.keys, Keys::HashImport) {
            imported
                .expect("queued hash import has transaction fieldsets")
                .execute(&database, args, reply)?;
        } else if let Some(search) = search.filter(|_| crate::search::is_command(args.at(0))) {
            search.run(staged, DatabaseId(selected), args, version, reply)?;
        } else if matches!(self.keys, Keys::BlockingList) {
            match Operation::parse(args) {
                Ok(operation) => operation.immediate_engine(&database, args, version, reply)?,
                Err(error) => resp::error(reply, error),
            }
        } else if self.execute_on(&database, version, reply, reply_start)? {
            return Err(io::Error::other("connection control in transaction"));
        }
        Ok(())
    }
}

fn scope_control(
    db: &impl Engine,
    waiters: &Waiters,
    args: resp::Args<'_>,
    version: RespVersion,
    reply: &mut Vec<u8>,
) -> io::Result<bool> {
    #[cfg(feature = "cluster")]
    if args.at(0).eq_ignore_ascii_case(b"SEARCH.CLUSTERINFO") {
        resp::error(
            reply,
            "-ERR Blocking module command called from transaction",
        );
        return Ok(true);
    }
    #[cfg(feature = "cluster")]
    if args.at(0).eq_ignore_ascii_case(b"SEARCH.CLUSTERREFRESH") {
        reply.extend_from_slice(resp::OK);
        return Ok(true);
    }
    #[cfg(feature = "timeseries")]
    if waiters.timeseries.command(
        args,
        reply,
        Some("-ERR Blocking module command called from transaction"),
    ) {
        return Ok(true);
    }
    Ok(args.at(0).eq_ignore_ascii_case(b"CONFIG")
        && waiters.config.command(db, waiters, args, version, reply)?)
}

impl<'a> ScopeRows<'a> {
    #[allow(clippy::too_many_arguments)]
    fn execute_transfer(
        &mut self,
        db: &impl Engine,
        waiters: &Waiters,
        publications: &dyn crate::pubsub::Source,
        selected: u64,
        args: resp::Args<'_>,
        reply: &mut Vec<u8>,
        reply_start: usize,
    ) -> io::Result<()> {
        #[cfg(all(feature = "search", not(feature = "replication")))]
        let _ = reply_start;
        match crate::transfer::Transfer::parse(
            args,
            selected,
            waiters.databases,
            waiters.cluster_mode(),
        ) {
            Ok(operation) => {
                DatabaseId(operation.source.0).with_key(operation.source.1, |source| {
                    DatabaseId(operation.destination.0).with_key(
                        operation.destination.1,
                        |destination| {
                            let pair = [source, destination];
                            let keys = if source == destination {
                                &pair[..1]
                            } else {
                                &pair[..]
                            };
                            let staged = Staged::new(&[], self)
                                .with_publications(publications)
                                .with_transaction_config(db, waiters);
                            #[cfg(feature = "replication")]
                            let mut effects = crate::replication::effects::Command::begin(
                                &staged, selected, args,
                            );
                            #[cfg(feature = "replication")]
                            effects.observe(&staged, destination);
                            let pushed = operation.commit(&staged, keys, |entries| {
                                let mut values = AtomicRows::new(entries, staged.command_time());
                                operation.apply(&mut values, 0, keys.len() - 1, reply)?;
                                Ok((values.changes, !values.list_pushes.is_empty()))
                            });
                            #[cfg(not(feature = "search"))]
                            let pushed = crate::indexing::reply(pushed, reply, reply_start, false);
                            let pushed = pushed?;
                            if pushed {
                                staged.list_pushed(destination);
                            }
                            #[cfg(feature = "replication")]
                            effects.finish(&staged, selected, args, &reply[reply_start..]);
                            Ok::<_, io::Error>(())
                        },
                    )
                })?;
            }
            Err(error) => resp::error(reply, error),
        }
        Ok(())
    }

    pub(crate) fn new(read: &'a dyn TransactionRead) -> Self {
        Self {
            read,

            indexes: BTreeMap::new(),
            expired: BTreeSet::new(),
            #[cfg(all(feature = "lua", feature = "replication"))]
            script_transfers: BTreeSet::new(),
            rows: AtomicRows {
                members: None,
                original: Cow::Owned(Vec::new()),
                changes: Vec::new(),
                patches: BTreeMap::new(),
                at: read.command_time(),
                list_pushes: Vec::new(),
                offset: 0,
                tracking_keys: None,
                expired: BTreeMap::new(),
                replay: crate::replay::replaying(),
            },
        }
    }

    /// Physical ownership follows the latest overlay, not its live deadline.
    /// An explicit deletion wins over an expired predecessor; a replacement
    /// remains stored even when its new deadline has already passed.
    #[cfg(not(feature = "search"))]
    fn retained(&self, index: usize) -> bool {
        match self.rows.changes[index] {
            TransactionEdit::Value(Change::Delete) => false,
            TransactionEdit::Value(Change::Put { .. })
            | TransactionEdit::Put { .. }
            | TransactionEdit::Representation { .. } => true,
            _ => self.rows.original[index].is_some() || self.expired.contains(&index),
        }
    }

    fn tracked_change(&self, index: usize) -> crate::client::tracking::Change {
        if crate::client::tracking::atomic_active()
            && let Some((key, _)) = self.indexes.iter().find(|(_, row)| **row == index)
        {
            crate::client::tracking::prepare_change(key, true)
        } else {
            Default::default()
        }
    }

    pub(crate) fn finish(mut self) -> (ScopeEdits, Vec<Vec<u8>>) {
        self.rows.list_pushes.sort_unstable();
        self.rows.list_pushes.dedup();
        let mut edits = Vec::new();
        let mut wakes = Vec::new();
        for (key, index) in std::mem::take(&mut self.indexes) {
            if self.rows.list_pushes.binary_search(&index).is_ok() {
                wakes.push(key.clone());
            }
            let change = self.rows.take_edit(index);
            if !matches!(change, TransactionEdit::Value(Change::Keep)) {
                edits.push((key, change));
            }
        }
        (edits, wakes)
    }
}

/// Run on the same index-aware overlay as EXEC without giving Lua access to
/// undeclared data rows. Native edits still see their private index records.
#[cfg(feature = "lua")]
pub(super) fn run_scoped_script(
    db: &impl Engine,
    database: u64,
    waiters: &Waiters,
    (logical, physical): (&[&[u8]], &[&[u8]]),
    publications: &crate::pubsub::Pending<'_>,
    run: impl FnOnce(
        crate::engine::DynEngineRef<'_>,
        Option<&crate::scripting::ScriptQuery<'_>>,
    ) -> io::Result<Vec<u8>>,
    #[cfg(feature = "replication")] images: Option<&mut crate::replication::effects::ScriptImages>,
) -> io::Result<(Vec<u8>, Vec<Vec<u8>>, bool)> {
    #[cfg(feature = "search")]
    let search = waiters.search.scope(waiters.search_distributed());
    db.command_scope(|read| {
        let mut rows = ScopeRows::new(read);
        let script_keys = crate::pipeline::ScriptKeys::Scoped { physical, logical };
        let engine = Staged::new(&[], &mut rows)
            .with_transaction_config(db, waiters)
            .with_publications(publications)
            .with_script_keys(Some(&script_keys));
        let scoped = Database::new(&engine, database).with_waiters(waiters);
        #[cfg(feature = "search")]
        let query = |args: resp::Args<'_>,
                     version: RespVersion,
                     out: &mut Vec<u8>,
                     execution: &mut crate::commands::NativeExecution<'_>| {
            search.run_script(&engine, DatabaseId(database), args, version, out, execution)
        };
        let reply = run(
            crate::engine::DynEngineRef(&scoped),
            #[cfg(feature = "search")]
            Some(&query),
            #[cfg(not(feature = "search"))]
            None,
        )?;
        if crate::scripting::ldb::discard_writes() {
            return Ok((Vec::new(), (reply, Vec::new(), false)));
        }
        #[cfg(feature = "search")]
        search.finish(&engine)?;
        #[cfg(feature = "replication")]
        if !publications.can_publish_script_scope() {
            return Err(io::Error::other(
                crate::scripting::KeyRejection::ReplicationBudget,
            ));
        }
        #[cfg(feature = "replication")]
        if let Some(images) = images {
            rows.rows
                .capture_script_images(images, physical, |_, key| rows.indexes.get(key).copied())?;
            for key in rows
                .script_transfers
                .iter()
                .filter(|key| !physical.contains(&key.as_slice()))
            {
                rows.rows
                    .capture_script_images(images, &[key.as_slice()], |_, key| {
                        rows.indexes.get(key).copied()
                    })?;
            }
        }
        #[cfg(not(feature = "replication"))]
        let _ = logical;
        let (edits, wakes) = rows.finish();
        Ok((edits, (reply, wakes, true)))
    })
}

impl Rows for ScopeRows<'_> {
    fn set_access(&mut self, index: usize, state: nazo_state::AccessMetadata) -> io::Result<()> {
        self.rows.set_access(index, state)
    }
    fn lookup(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        match self.indexes.get(key) {
            Some(index) => self.rows.entry(*index),
            None => self.read.entry(key),
        }
    }
    #[cfg(not(feature = "search"))]
    fn observed_lookup(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        match self.indexes.get(key) {
            Some(&index) => {
                let entry = self.rows.entry(index);
                (entry, entry.is_none() && self.retained(index))
            }
            None => self.read.observed_entry(key),
        }
    }
    fn dynamic_keys(&self) -> bool {
        true
    }
    #[cfg(all(feature = "lua", feature = "replication"))]
    fn record_script_transfer(&mut self, keys: &[&[u8]]) {
        self.script_transfers
            .extend(keys.iter().map(|key| key.to_vec()));
    }
    fn visit_stored_keys(&self, visit: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let mut retained = vec![false; self.rows.original.len()];
        self.read.visit_stored_keys(&mut |key| {
            if let Some(&index) = self.indexes.get(key) {
                retained[index] = true;
                if matches!(
                    self.rows.changes[index],
                    TransactionEdit::Value(Change::Delete)
                ) {
                    return Ok(());
                }
            }
            visit(key)
        })?;
        for (key, &index) in &self.indexes {
            if !retained[index]
                && matches!(
                    self.rows.changes[index],
                    TransactionEdit::Value(Change::Put { .. })
                        | TransactionEdit::Put { .. }
                        | TransactionEdit::Representation { .. }
                )
            {
                visit(key)?;
            }
        }
        Ok(())
    }
    fn visit(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.read.visit(&mut |key, original| {
            let entry = if let Some(index) = self.indexes.get(key) {
                self.rows.entry(*index)
            } else {
                Some(original)
            };
            if let Some(entry) = entry {
                visit(key, entry.value)?;
            }
            Ok(())
        })?;
        for (key, &index) in &self.indexes {
            if self.rows.original[index].is_none()
                && let Some(entry) = self.rows.entry(index)
            {
                visit(key, entry.value)?;
            }
        }
        Ok(())
    }

    fn resolve(&mut self, key: &[u8]) -> io::Result<usize> {
        if let Some(index) = self.indexes.get(key) {
            return Ok(*index);
        }
        let index = self.rows.original.len();
        let (original, expired) = self.read.observed_entry(key);
        if expired {
            self.expired.insert(index);
        }
        self.rows.original.to_mut().push(original);
        self.rows.changes.push(Change::Keep.into());
        self.indexes.insert(key.to_vec(), index);
        Ok(index)
    }

    fn reclaim(&mut self, index: usize) -> io::Result<bool> {
        if self.expired.contains(&index) {
            let tracking = self.tracked_change(index);
            self.rows.patches.remove(&index);
            self.rows.changes[index] = Change::Delete.into();
            self.expired.remove(&index);
            tracking.commit();

            return Ok(true);
        }
        Ok(false)
    }
    fn expired(&self, index: usize) -> bool {
        self.expired.contains(&index) || self.rows.expired(index)
    }
    fn command_time(&self) -> Instant {
        self.rows.command_time()
    }
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        self.rows.entry(index)
    }
    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        let deleted = matches!(change, Change::Delete);
        let changed =
            !matches!(change, Change::Keep) && (!deleted || self.rows.entry(index).is_some());
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.set(index, change)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        Ok(())
    }
    #[cfg(not(feature = "search"))]
    fn delete_retained(&mut self, index: usize) -> io::Result<()> {
        if self.rows.entry(index).is_some() || !self.retained(index) {
            return self.set(index, Change::Delete);
        }
        // Explicit metadata removal is physical, even with lazy expiry off.
        // Ordinary DEL/UNLINK still use set and retain their live-row contract.

        let tracking = self.tracked_change(index);
        self.rows.patches.remove(&index);
        self.rows.changes[index] = Change::Delete.into();
        self.expired.remove(&index);
        tracking.commit();

        Ok(())
    }
    fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        let tracking = self.tracked_change(index);
        self.rows.put_object(index, value, expires_at, no_evict)?;
        tracking.commit();

        Ok(())
    }
    fn metadata(
        &mut self,
        index: usize,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        let tracking = self.tracked_change(index);
        self.rows.metadata(index, expires_at, no_evict)?;
        tracking.commit();

        Ok(())
    }
    fn byte_edit(&mut self, index: usize, edit: nazo_state::ByteEdit) -> io::Result<()> {
        let changed = match &edit {
            nazo_state::ByteEdit::Value(Change::Keep) => false,
            nazo_state::ByteEdit::Value(Change::Delete) => self.rows.entry(index).is_some(),
            nazo_state::ByteEdit::Value(Change::Put { .. }) => true,
            nazo_state::ByteEdit::Patch(patch) => !patch.is_empty(),
        };
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.byte_edit(index, edit)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        Ok(())
    }
    fn touch(&mut self, index: usize) -> io::Result<()> {
        let changed = self.rows.entry(index).is_some();
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.touch(index)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        Ok(())
    }
    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        let changed = self.rows.entry(index).is_some();
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.expire(index, at)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        Ok(())
    }
    fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        at: Option<Instant>,
    ) -> io::Result<()> {
        self.rows.representation(index, value, at)
    }
    fn list_pushed(&mut self, index: usize) {
        self.rows.list_pushed(index);
    }
}

pub(super) struct ConnectionState<'a> {
    pub(super) connection_db: &'a mut u64,
    pub(super) fieldsets: &'a mut crate::himport::Fieldsets,
    pub(super) connection_replies: &'a mut crate::client::ReplyState,
}

impl Transaction {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_scoped(
        self,
        candidates: &[(Vec<u8>, super::RowUse)],
        bound: usize,
        db: &impl Engine,
        state: ConnectionState<'_>,
        connection: &mut crate::session::controls::Controls<'_>,
        watches: Option<&Watches>,
        waiters: &Waiters,
        subscriptions: &mut crate::session::pubsub::Context<'_, '_>,
        #[cfg(feature = "lua")] invocation: &io::Result<Option<crate::scripting::Invocation<'_>>>,
        #[cfg(feature = "lua")] scripts: Option<crate::scripting::ExecCache<'_>>,
        #[cfg(all(feature = "lua", feature = "replication"))] apply: Option<
            std::sync::MutexGuard<'_, ()>,
        >,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let ConnectionState {
            connection_db,
            fieldsets,
            connection_replies,
        } = state;
        let _capture = nazo_state::AccessSnapshot::enter();
        let version = connection.version();
        let mut reply = Vec::new();
        let mut replies = *connection_replies;
        let mut pause = waiters.clients.pause_snapshot();
        let mut delayed = Vec::new();
        let mut selected = *connection_db;

        let publications = crate::pubsub::Pending::new(waiters);
        let search = self
            .commands
            .iter()
            .any(|command| {
                #[cfg(all(feature = "lua", feature = "search"))]
                if matches!(command.keys, Keys::Eval | Keys::Fcall) {
                    return true;
                }
                crate::search::is_command(command.args().at(0))
            })
            .then(|| waiters.search.scope(waiters.search_distributed()));

        let mut imported = self
            .commands
            .iter()
            .any(|command| matches!(command.keys, Keys::HashImport))
            .then(|| fieldsets.clone());
        #[cfg(feature = "cluster")]
        let mut cluster_seed = waiters
            .cluster
            .as_deref()
            .filter(|_| {
                self.commands
                    .iter()
                    .any(|command| crate::hash_slot::changes_slots(command.args()))
            })
            .map(|cluster| (cluster, waiters.follower.role_view()));
        #[cfg(feature = "cluster")]
        let mut cluster_pending = None;
        let _tracking = crate::client::tracking::atomic();
        #[cfg(feature = "lua")]
        let mut catalog: Option<crate::scripting::CatalogExec<'_>> = None;
        let result = db.command_scope(|read| {
            if watches.is_some_and(|w| w.changed_at(read.command_time())) {
                return Ok((Vec::new(), (false, Vec::new())));
            }
            #[cfg(feature = "cluster")]
            if let Some((cluster, role)) = cluster_seed.take() {
                cluster_pending = Some(crate::cluster::Pending::begin(cluster, role)?);
            }
            if replies.enabled() {
                reply.extend_from_slice(resp::numeric_line(
                    &mut [0; 24],
                    b'*',
                    self.commands.len() as i64,
                ));
            }
            let mut reply_start = reply.len();
            let mut sets = nazo_state::native::ScopedSets::new(|key| {
                crate::client::tracking::prepare_change(key, true).commit()
            });
            let mut rows = ScopeRows::new(read);
            if let Some(backend) = db.set_backend()
                && (cfg!(feature = "search") || !db.opaque_search_catalog())
            {
                use nazo_state::native::ScopeEntry;
                // No joint command may see only half of a move/intersection.
                // Missing peers borrow one immutable empty base for this scope.
                read.prepare_set_peers(
                    &mut candidates
                        .iter()
                        .filter(|(_, role)| *role != super::RowUse::Value)
                        .map(|(key, _)| key.as_slice()),
                );
                let mut joint_ready = true;
                let mut bases = Vec::new();
                for (key, role) in candidates {
                    let joint = *role == super::RowUse::Members;
                    let mut entry = read.scope_entry(key);
                    if role.uses_fields() != matches!(entry, ScopeEntry::Hash { .. })
                        || (*role == super::RowUse::Sequences)
                            != matches!(entry, ScopeEntry::Sequences { .. })
                        || (*role == super::RowUse::Scores)
                            != matches!(entry, ScopeEntry::Scores { .. })
                    {
                        joint_ready &= !joint;
                        continue;
                    }
                    let indexed =
                        matches!(entry, ScopeEntry::Hash { .. }) && db.search_matches(key);
                    if !read.permits_set_delta(key) || (indexed && search.is_some()) {
                        joint_ready &= !joint;
                        continue;
                    }
                    if joint
                        && matches!(entry, ScopeEntry::Bytes(None))
                        && !read.expired(key)
                        && let Some(empty) = read.vacant_set()
                    {
                        entry = empty;
                    }
                    if entry.can_stage(
                        bound,
                        backend.stages_deadlines(),
                        *role == super::RowUse::PurgeFields,
                    ) {
                        bases.push((key, joint, entry, indexed));
                    } else if joint {
                        joint_ready = false;
                    }
                }
                let now = if !bases.is_empty() && db.lazy_expiry_enabled() {
                    crate::engine::clock()
                        .sample_at(read.command_time())
                        .and_then(|(w, _)| w.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(u64::MAX, |t| t.as_millis() as u64)
                } else {
                    0
                };
                for (key, joint, entry, indexed) in bases {
                    if joint && !joint_ready {
                        continue;
                    }
                    let bound_row = if indexed {
                        #[cfg(feature = "search")]
                        {
                            db.search_cache().is_some_and(|cache| {
                                sets.bind_document(key, entry, now, bound, cache)
                            })
                        }
                        #[cfg(not(feature = "search"))]
                        {
                            false
                        }
                    } else {
                        sets.bind(key, entry, now, bound)
                    };
                    if bound_row {
                        rows.indexes.insert(key.clone(), rows.rows.changes.len());
                        rows.rows.original.to_mut().push(None);
                        rows.rows.changes.push(Change::Keep.into());
                    }
                }
            }
            rows.rows.members = sets.backend();
            #[cfg(all(feature = "lua", feature = "replication"))]
            let mut replicated_script_writes = false;
            for command in &self.commands {
                replies.filter(&mut reply, reply_start);
                reply_start = reply.len();
                let args = command.args();
                let _authority = connection.authority();
                let _access = nazo_state::AccessNoTouch::client(connection.no_touch());
                let version = connection.version();
                subscriptions.version(version);
                if !crate::acl::current_multi(args, &mut reply) {
                    continue;
                }
                let monitor = crate::client::monitor::Command::enter(args, selected);
                if replies.command(args, &mut reply) {
                    continue;
                }
                if crate::client::tracking::command_current(db, &waiters.clients, args, &mut reply)?
                {
                    continue;
                }
                if let Some(push) = subscriptions.command(args, &mut reply, &publications)? {
                    if push {
                        reply_start = reply.len();
                    }
                    continue;
                }
                if crate::client::pause::control(args)
                    && pause.command(args, db.command_time(), &mut reply)
                {
                    continue;
                }
                #[cfg(feature = "replication")]
                let replica_control = matches!(command.keys, Keys::Replica);
                #[cfg(not(feature = "replication"))]
                let replica_control = false;
                if replica_control || client_control(args) || crate::persistence::deferred(args) {
                    delayed.push((reply.len(), args, replies.enabled(), version));
                    continue;
                }
                if matches!(command.keys, Keys::Select) {
                    match super::selected_database(args, waiters) {
                        Ok(id) => {
                            selected = id;
                            monitor.database(selected);
                            reply.extend_from_slice(resp::OK);
                        }
                        Err(error) => resp::error(&mut reply, error),
                    }
                    continue;
                }
                if matches!(command.keys, Keys::Transfer) {
                    rows.execute_transfer(
                        db,
                        waiters,
                        &publications,
                        selected,
                        args,
                        &mut reply,
                        reply_start,
                    )?;
                    continue;
                }
                if self.execute_session_command(args, waiters, &mut reply) {
                    continue;
                }
                #[cfg(feature = "replication")]
                if args.at(0).eq_ignore_ascii_case(b"FAILOVER") {
                    waiters.failover.command(waiters, args, &mut reply)?;
                    continue;
                }
                if scope_control(db, waiters, args, version, &mut reply)? {
                    continue;
                }
                #[cfg(feature = "lua")]
                if let Keys::Script(control) = command.keys {
                    scripts.as_ref().expect("planned script cache")
                        .control(control, waiters, args, &mut reply)?;
                    if super::reply_exceeds_limit(&replies, &reply, reply_start) {
                        return Err(io::Error::other("transaction result exceeds service limit"));
                    }
                    continue;
                }
                #[cfg(feature = "lua")]
                if let Keys::FunctionRead(read) = command.keys {
                    read.queued(waiters, args, version, invocation, &mut reply, self.lua_cluster_admitted && selected == 0)?;
                    if super::reply_exceeds_limit(&replies, &reply, reply_start) {
                        return Err(io::Error::other("transaction result exceeds service limit"));
                    }
                    continue;
                }
                let staged = Staged::new(&[], &mut rows)
                    .with_set(sets.backend())
                    .with_publications(&publications)
                    .with_transaction_config(db, waiters);
                #[cfg(feature = "lua")]
                if let Keys::FunctionWrite(write) = command.keys {
                    let _changed = write.queued(&staged, waiters, args, invocation, &mut catalog, &mut reply, self.lua_cluster_admitted && selected == 0)?;
                    #[cfg(feature = "replication")]
                    { replicated_script_writes |= _changed; }
                    if super::reply_exceeds_limit(&replies, &reply, reply_start) {
                        return Err(io::Error::other("transaction result exceeds service limit"));
                    }
                    continue;
                }
                #[cfg(feature = "lua")]
                if matches!(command.keys, Keys::Eval | Keys::Fcall) {
                    // The generic scope can project indexed document edits.
                    // Keep the resident-delta path separate until Lua can read
                    // that overlay through the same native operations.
                    if !candidates.is_empty() {
                        resp::error(
                            &mut reply,
                            "-ERR scripting is not supported with projected rows in whole-store transactions",
                        );
                    } else {
                        let script_keys =
                            crate::pipeline::ScriptKeys::queued(args, Some(DatabaseId(selected)));
                        let staged = staged.with_script_keys(script_keys.as_ref());
                        let database = Database::new(&staged, selected).with_waiters(waiters);
                        let indexed = |key: &[u8]| {
                            !cfg!(feature = "search")
                                && DatabaseId(selected).with_key(key, |physical| db.search_matches(physical))
                        };
                        #[cfg(feature = "search")]
                        let query = |args: resp::Args<'_>, version: RespVersion, out: &mut Vec<u8>, execution: &mut crate::commands::NativeExecution<'_>| {
                            search.as_ref().expect("planned search scope")
                                .run_script(&staged, DatabaseId(selected), args, version, out, execution)
                        };
                        #[cfg(feature = "search")]
                        let query: Option<&crate::scripting::ScriptQuery<'_>> = Some(&query);
                        #[cfg(not(feature = "search"))]
                        let query = None;
                        #[cfg(feature = "replication")]
                        let effects = crate::replication::effects::Command::capture(&database, selected, args);
                        if matches!(command.keys, Keys::Fcall) {
                            crate::scripting::queued_fcall(
                                &database, waiters, version, args, &mut reply, indexed, invocation, self.lua_cluster_admitted && selected == 0, query,
                            )?;
                        } else {
                            crate::scripting::queued_eval(
                                &database, waiters, crate::scripting::QueuedEval {
                                    cache: scripts.as_ref().expect("planned script cache").view(),
                                    version,
                                    cluster_routed: self.lua_cluster_admitted && selected == 0,
                                }, args, &mut reply, indexed, query,
                            )?;
                        }
                        #[cfg(feature = "replication")]
                        if let Some(effects) = effects {
                            replicated_script_writes |= effects.finish_staged_script(&database)?;
                        }
                    }
                    if super::reply_exceeds_limit(&replies, &reply, reply_start) {
                        return Err(io::Error::other("transaction result exceeds service limit"));
                    }
                    continue;
                }
                command.execute_in_scope(
                    &staged,
                    waiters,
                    selected,
                    version,
                    connection,
                    imported.as_mut(),
                    search.as_ref(),
                    &mut reply,
                    reply_start,
                )?;
                #[cfg(feature = "search")]
                sets.project_documents(&crate::commands::Adapter(&staged))?;
                if super::reply_exceeds_limit(&replies, &reply, reply_start) {
                    return Err(io::Error::other("transaction result exceeds service limit"));
                }
            }
            replies.filter(&mut reply, reply_start);
            if let Some(search) = &search {
                search.finish(
                    &Staged::new(&[], &mut rows)
                        .with_index_state(db)
                        .with_memory_view(db.memory_view()),
                )?;
            }
            #[cfg(all(feature = "lua", feature = "replication"))]
            if replicated_script_writes && !publications.can_publish_script_scope() {
                return Err(io::Error::other(crate::scripting::KeyRejection::ReplicationBudget));
            }
            sets.finish(|index, edit| rows.rows.changes[index] = edit)?;
            let (edits, wakes) = rows.finish();
            #[cfg(feature = "cluster")]
            if let Some(pending) = &mut cluster_pending {
                pending.prepare()?;
            }
            Ok((edits, (true, wakes)))
        });
        #[cfg(feature = "cluster")]
        let mut cluster_published = None;
        #[cfg(feature = "cluster")]
        if let Some(pending) = cluster_pending.take()
            && result.is_ok()
        {
            match pending.publish(db) {
                Ok(published) => cluster_published = Some(published),
                Err(error) => {
                    subscriptions.rollback();
                    return Err(error);
                }
            }
        }
        #[cfg(feature = "cluster")]
        if let Some(published) = cluster_published
            && let Err(error) = published.finish()
        {
            subscriptions.rollback();
            return Err(error);
        }

        let (committed, wakes) = match result {
            Ok(result) => result,
            Err(error) => {
                subscriptions.rollback();
                #[cfg(all(feature = "lua", feature = "replication"))]
                if let Some(rejection @ crate::scripting::KeyRejection::ReplicationBudget) = error
                    .get_ref()
                    .and_then(|cause| cause.downcast_ref::<crate::scripting::KeyRejection>())
                {
                    rejection.reply(out);
                    return Ok(());
                }
                return Err(error);
            }
        };
        #[cfg(feature = "lua")]
        if committed && let Some(catalog) = catalog {
            if catalog.changed() {
                db.confirm_current_write()?;
            }
            catalog.commit()?;
        }
        #[cfg(feature = "lua")]
        if committed && let Some(scripts) = scripts {
            scripts.publish(db)?;
        }
        if committed {
            subscriptions.commit();
            publications.commit()?;
            #[cfg(all(feature = "lua", feature = "replication"))]
            drop(apply);
            waiters.clients.publish_pause(db, pause);
            if let Some(imported) = imported {
                *fieldsets = imported;
            }
            let mut controls = Vec::with_capacity(delayed.len());
            let deferred_jobs = crate::persistence::Batch::enter();
            for (at, args, emit, version) in delayed {
                let mut control = Vec::new();
                if client_control(args) {
                    let current = self
                        .client
                        .clone()
                        .unwrap_or_else(|| crate::client::Record::new(-1));
                    waiters.clients.command(&current, args, &mut control);
                } else if crate::persistence::deferred(args) {
                    if !waiters
                        .persistence
                        .command(db, waiters, args, version, &mut control)?
                    {
                        waiters
                            .config
                            .command(db, waiters, args, version, &mut control)?;
                    }
                } else {
                    #[cfg(feature = "replication")]
                    waiters.follower.command(args, &mut control);
                }
                controls.push((at, emit, control));
            }
            for (at, emit, control) in controls.into_iter().rev() {
                if emit {
                    reply.splice(at..at, control);
                }
            }
            drop(deferred_jobs);
            for key in wakes {
                waiters.lists.pushed_physical(&key);
            }
            *connection_db = selected;
            *connection_replies = replies;
            out.extend(reply);
        } else if connection_replies.enabled() {
            out.extend_from_slice(match version {
                RespVersion::Resp2 => b"*-1\r\n",
                RespVersion::Resp3 => b"_\r\n",
            });
        }
        Ok(())
    }
}
