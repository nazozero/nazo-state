use super::{AtomicRows, Keys, Transaction, Watches, client_control};
use crate::{
    blocking_list::Operation,
    database::Database,
    engine::{Engine, execute_version},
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
mod opaque_tests;

/// A script owns only keys and changed values. Untouched values remain borrowed
/// under the storage scope, including keys discovered by a Lua callback.
pub(crate) struct ScopeRows<'a> {
    read: &'a dyn TransactionRead,
    indexes: BTreeMap<Vec<u8>, usize>,
    expired: BTreeSet<usize>,
    rows: AtomicRows<'a>,
    #[cfg(feature = "lua")]
    watches: Option<std::sync::Arc<crate::script::watch::Scope>>,
    #[cfg(feature = "lua")]
    finished: bool,
}

impl<'a> ScopeRows<'a> {
    pub(crate) fn new(read: &'a dyn TransactionRead) -> Self {
        Self {
            read,
            #[cfg(feature = "lua")]
            watches: None,
            #[cfg(feature = "lua")]
            finished: false,
            indexes: BTreeMap::new(),
            expired: BTreeSet::new(),
            rows: AtomicRows {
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

    #[cfg(feature = "lua")]
    pub(crate) fn with_watches(
        mut self,
        watches: std::sync::Arc<crate::script::watch::Scope>,
    ) -> Self {
        self.watches = Some(watches);
        self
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

    #[cfg(feature = "lua")]
    fn service_watches(&self) {
        if let Some(watches) = &self.watches {
            #[cfg(feature = "cluster")]
            watches.routes.service(watches, |key, at| {
                Ok(self
                    .lookup(key)
                    .is_some_and(|entry| entry.expires_at.is_none_or(|deadline| deadline > at)))
            });
            watches.service(|key| self.lookup(key), |key| self.read.entry(key));
        }
    }

    #[cfg(feature = "lua")]
    fn changed(&self, index: usize, deleted: bool) {
        if let Some(watches) = &self.watches
            && watches.has_registrations()
            && let Some((key, _)) = self.indexes.iter().find(|(_, row)| **row == index)
        {
            watches.changed(key, deleted);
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
        #[cfg(feature = "lua")]
        {
            self.service_watches();
            self.finished = true;
        }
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

#[cfg(feature = "lua")]
impl Drop for ScopeRows<'_> {
    fn drop(&mut self) {
        if !self.finished {
            #[cfg(feature = "lua")]
            self.service_watches();
        }
    }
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
            #[cfg(feature = "lua")]
            self.changed(index, true);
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
        #[cfg(feature = "lua")]
        self.service_watches();
        let deleted = matches!(change, Change::Delete);
        let changed =
            !matches!(change, Change::Keep) && (!deleted || self.rows.entry(index).is_some());
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.set(index, change)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        if changed {
            #[cfg(feature = "lua")]
            self.changed(index, deleted);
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
        #[cfg(feature = "lua")]
        self.service_watches();
        let tracking = self.tracked_change(index);
        self.rows.patches.remove(&index);
        self.rows.changes[index] = Change::Delete.into();
        self.expired.remove(&index);
        tracking.commit();
        #[cfg(feature = "lua")]
        self.changed(index, true);
        Ok(())
    }
    fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        #[cfg(feature = "lua")]
        self.service_watches();
        let tracking = self.tracked_change(index);
        self.rows.put_object(index, value, expires_at, no_evict)?;
        tracking.commit();
        #[cfg(feature = "lua")]
        self.changed(index, false);
        Ok(())
    }
    fn metadata(
        &mut self,
        index: usize,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        #[cfg(feature = "lua")]
        self.service_watches();
        let tracking = self.tracked_change(index);
        self.rows.metadata(index, expires_at, no_evict)?;
        tracking.commit();
        #[cfg(feature = "lua")]
        self.changed(index, false);
        Ok(())
    }
    fn byte_edit(&mut self, index: usize, edit: nazo_state::ByteEdit) -> io::Result<()> {
        #[cfg(feature = "lua")]
        self.service_watches();
        #[cfg(feature = "lua")]
        let deleted = matches!(edit, nazo_state::ByteEdit::Value(Change::Delete));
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
        if changed {
            #[cfg(feature = "lua")]
            self.changed(index, deleted);
        }
        Ok(())
    }
    fn touch(&mut self, index: usize) -> io::Result<()> {
        #[cfg(feature = "lua")]
        self.service_watches();
        let changed = self.rows.entry(index).is_some();
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.touch(index)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        if changed {
            #[cfg(feature = "lua")]
            self.changed(index, false);
        }
        Ok(())
    }
    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        #[cfg(feature = "lua")]
        self.service_watches();
        let changed = self.rows.entry(index).is_some();
        let tracking = changed.then(|| self.tracked_change(index));
        self.rows.expire(index, at)?;
        if let Some(tracking) = tracking {
            tracking.commit();
        }
        if changed {
            #[cfg(feature = "lua")]
            self.changed(index, at.is_some_and(|at| at <= self.rows.command_time()));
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

impl Transaction {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_scoped(
        self,
        db: &impl Engine,
        connection_db: &mut u64,
        fieldsets: &mut crate::himport::Fieldsets,
        connection_replies: &mut crate::client::ReplyState,
        connection: &mut crate::session::controls::Controls<'_>,
        watches: Option<&Watches>,
        waiters: &Waiters,
        subscriptions: &mut crate::session::pubsub::Context<'_, '_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let _capture = nazo_state::AccessSnapshot::enter();
        let version = connection.version();
        let mut reply = Vec::new();
        let mut replies = *connection_replies;
        let mut pause = waiters.clients.pause_snapshot();
        let mut delayed = Vec::new();
        let mut selected = *connection_db;
        #[cfg(feature = "lua")]
        let script_admission = self
            .runs_script()
            .then(|| crate::script::Admission::capture(waiters));
        let publications = crate::pubsub::Pending::new(waiters);
        let search = self
            .commands
            .iter()
            .any(|command| {
                command.keys.is_script() || crate::search::is_command(command.args().at(0))
            })
            .then(|| waiters.search.scope(waiters.search_distributed()));
        #[cfg(feature = "lua")]
        let watched = self
            .runs_script()
            .then(|| crate::script::watch::Guard::new(&waiters.scripts, db))
            .transpose()?;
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
        let result = db.command_scope(|read| {
            if watches.is_some_and(|w| {
                w.0.iter()
                    .any(|(_, token)| !token.unchanged_at(read.command_time()))
            }) {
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
            let mut rows = ScopeRows::new(read);
            #[cfg(feature = "lua")]
            if let Some(watched) = &watched {
                rows = rows.with_watches(watched.scope.clone());
            }
            for command in &self.commands {
                replies.filter(&mut reply, reply_start);
                reply_start = reply.len();
                let args = command.args();
                #[cfg(feature = "timeseries")]
                let _deadline = match &command.keys {
                    Keys::TimeseriesLocal(deadline) => Some(
                        crate::timeseries_cluster::native::Deadline::enter(**deadline),
                    ),
                    _ => None,
                };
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
                    let selected_id = if waiters.cluster_mode() {
                        crate::hash_slot::select_database(args.at(1)).map(|()| 0)
                    } else {
                        waiters.databases.select(args.at(1))
                    };
                    match selected_id {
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
                    match crate::transfer::Transfer::parse(
                        args,
                        selected,
                        waiters.databases,
                        waiters.cluster_mode(),
                    ) {
                        Ok(operation) => {
                            DatabaseId(operation.source.0).with_key(
                                operation.source.1,
                                |source| {
                                    DatabaseId(operation.destination.0).with_key(
                                        operation.destination.1,
                                        |destination| {
                                            let pair = [source, destination];
                                            let keys = if source == destination {
                                                &pair[..1]
                                            } else {
                                                &pair[..]
                                            };
                                            let staged = Staged::new(&[], &mut rows)
                                                .with_publications(&publications)
                                                .with_lazy_expiry(db.lazy_expiry_enabled())
                                                .with_array_config(db.array_config())
                                                .with_index_state(db)
                                                .with_memory_view(db.memory_view())
                                                .with_stream_config(db.stream_config())
                                                .with_bitmap_roaring(db.bitmap_roaring())
                                                .with_bitmap_max_bytes(db.bitmap_max_bytes())
                                                .with_cluster_mode(waiters.cluster_mode());
                                            #[cfg(feature = "replication")]
                                            let mut effects =
                                                crate::replication::effects::Command::begin(
                                                    &staged, selected, args,
                                                );
                                            #[cfg(feature = "replication")]
                                            effects.observe(&staged, destination);
                                            let pushed =
                                                operation.commit(&staged, keys, |entries| {
                                                    let mut values = AtomicRows::new(
                                                        entries,
                                                        staged.command_time(),
                                                    );
                                                    operation.apply(
                                                        &mut values,
                                                        0,
                                                        keys.len() - 1,
                                                        &mut reply,
                                                    )?;
                                                    Ok((
                                                        values.changes,
                                                        !values.list_pushes.is_empty(),
                                                    ))
                                                });
                                            #[cfg(not(feature = "search"))]
                                            let pushed = crate::indexing::reply(
                                                pushed,
                                                &mut reply,
                                                reply_start,
                                                false,
                                            );
                                            let pushed = pushed?;
                                            if pushed {
                                                staged.list_pushed(destination);
                                            }
                                            #[cfg(feature = "replication")]
                                            effects.finish(
                                                &staged,
                                                selected,
                                                args,
                                                &reply[reply_start..],
                                            );
                                            Ok::<_, io::Error>(())
                                        },
                                    )
                                },
                            )?;
                        }
                        Err(error) => resp::error(&mut reply, error),
                    }
                    continue;
                }
                if crate::acknowledgement::is_wait(args.at(0)) {
                    crate::acknowledgement::wait(
                        args,
                        false,
                        #[cfg(feature = "replication")]
                        Some(waiters.primary.clone()),
                        #[cfg(feature = "replication")]
                        self.write_offset,
                        &mut reply,
                    );
                    continue;
                }
                if args.at(0).eq_ignore_ascii_case(b"UNWATCH") {
                    reply.extend_from_slice(resp::OK);
                    continue;
                }
                #[cfg(feature = "replication")]
                if args.at(0).eq_ignore_ascii_case(b"FAILOVER") {
                    waiters.failover.command(waiters, args, &mut reply)?;
                    continue;
                }
                #[cfg(feature = "cluster")]
                if args.at(0).eq_ignore_ascii_case(b"SEARCH.CLUSTERINFO") {
                    resp::error(
                        &mut reply,
                        "-ERR Blocking module command called from transaction",
                    );
                    replies.filter(&mut reply, reply_start);
                    continue;
                }
                #[cfg(feature = "cluster")]
                if args.at(0).eq_ignore_ascii_case(b"SEARCH.CLUSTERREFRESH") {
                    reply.extend_from_slice(resp::OK);
                    replies.filter(&mut reply, reply_start);
                    continue;
                }
                #[cfg(feature = "timeseries")]
                if waiters.timeseries.command(
                    args,
                    &mut reply,
                    Some("-ERR Blocking module command called from transaction"),
                ) {
                    replies.filter(&mut reply, reply_start);
                    continue;
                }
                if args.at(0).eq_ignore_ascii_case(b"CONFIG")
                    && waiters
                        .config
                        .command(db, waiters, args, version, &mut reply)?
                {
                    replies.filter(&mut reply, reply_start);
                    continue;
                }
                let staged = Staged::new(&[], &mut rows)
                    .with_publications(&publications)
                    .with_lazy_expiry(db.lazy_expiry_enabled())
                    .with_array_config(db.array_config())
                    .with_index_state(db)
                    .with_memory_view(db.memory_view())
                    .with_stream_config(db.stream_config())
                    .with_bitmap_roaring(db.bitmap_roaring())
                    .with_bitmap_max_bytes(db.bitmap_max_bytes())
                    .with_cluster_mode(waiters.cluster_mode())
                    .with_script_mode(command.keys.is_script());
                let database = Database::new(&staged, selected).with_waiters(waiters);
                if connection.command(&staged, selected, waiters, args, &mut reply)? {
                    // Connection changes take effect before the following child.
                } else if args.at(0).eq_ignore_ascii_case(b"INFO") {
                    crate::session::info::run(&staged, waiters, args, version, &mut reply)?;
                } else if args.at(0).eq_ignore_ascii_case(b"ROLE") {
                    let clustered = {
                        #[cfg(feature = "cluster")]
                        {
                            waiters
                                .cluster
                                .as_ref()
                                .is_some_and(|cluster| cluster.scoped_role(&mut reply))
                        }
                        #[cfg(not(feature = "cluster"))]
                        {
                            false
                        }
                    };
                    if !clustered {
                        waiters.role(args, &mut reply);
                    }
                } else if matches!(command.keys, Keys::HashImport) {
                    imported
                        .as_mut()
                        .unwrap()
                        .execute(&database, args, &mut reply)?;
                } else if command.keys.is_script() {
                    #[cfg(feature = "lua")]
                    {
                        let prepared = if crate::script::uses_functions(args.at(0)) {
                            let program = crate::script::staged_library(
                                &staged,
                                args,
                                &waiters.scripts,
                                version,
                                &mut reply,
                            )?;
                            if program.is_none() {
                                continue;
                            }
                            program
                        } else {
                            None
                        };
                        crate::script::eval_staged(
                            &staged,
                            args,
                            waiters,
                            version,
                            prepared,
                            crate::script::entry(args.at(0)).then(|| crate::script::Context {
                                database: DatabaseId(selected),
                                databases: waiters.databases,
                                cluster: waiters.cluster_mode(),
                                search: search.as_ref().expect("script acquired search scope"),
                                waiters,
                                #[cfg(feature = "cluster")]
                                routing: waiters.cluster.as_ref().and_then(|_| {
                                    watched.as_ref().map(|guard| guard.scope.as_ref())
                                }),
                                admission: script_admission
                                    .expect("script acquired admission snapshot"),
                            }),
                            &mut reply,
                        );
                    }
                } else if search
                    .as_ref()
                    .is_some_and(|_| crate::search::is_command(args.at(0)))
                {
                    search.as_ref().unwrap().run(
                        &staged,
                        DatabaseId(selected),
                        args,
                        version,
                        &mut reply,
                    )?;
                } else if matches!(command.keys, Keys::BlockingList) {
                    match Operation::parse(args) {
                        Ok(operation) => {
                            operation.immediate_engine(&database, args, version, &mut reply)?
                        }
                        Err(error) => resp::error(&mut reply, error),
                    }
                } else if execute_version(&database, args, &mut reply, version)? {
                    return Err(io::Error::other("connection control in transaction"));
                }
                replies.filter(&mut reply, reply_start);
                if reply.len() > resp::MAX_FRAME {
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
            match pending.publish() {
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
        #[cfg(feature = "lua")]
        if let Some(watched) = &watched {
            watched.publish(db, result.is_ok())?;
        }
        let (committed, wakes) = match result {
            Ok(result) => result,
            Err(error) => {
                subscriptions.rollback();
                return Err(error);
            }
        };
        if committed {
            subscriptions.commit();
            publications.commit()?;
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
