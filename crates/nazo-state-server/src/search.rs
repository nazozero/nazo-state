//! Query Engine index catalog and RESP command admission. Only FT commands take
//! the catalog lock. Schemas live in the same WAL as their source documents.
use crate::commands::CommandBudget as _;
pub(crate) mod aggregate;
pub(crate) use aggregate::distributed;
mod catalog;
pub(crate) mod config;
mod cursor;
mod debug;
mod definition;
mod expression;
pub(crate) mod hybrid;
pub(crate) mod info;
pub(crate) mod language;
pub(crate) mod legacy;
mod legacy_add;
mod loader;
mod presentation;
pub(crate) mod profile;
pub(crate) mod projection;
pub(crate) mod query;
pub(crate) use catalog::new_identity;

use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::{DatabaseId, native::search::SearchIndex};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io,
    sync::{Mutex, MutexGuard},
};

// All logical keys beginning with ff have at least nine physical prefix bytes.
const CATALOG: &[u8] = b"\xffFT";
type Indices = BTreeMap<Vec<u8>, SearchIndex>;
#[derive(Default)]
pub(super) struct Catalog {
    state: std::sync::LazyLock<Box<Mutex<catalog::State>>>,
    cursors: std::sync::LazyLock<Box<Mutex<cursor::Cursors>>>,
    pub(crate) settings: Mutex<config::Settings>,
}
impl Catalog {
    #[cfg(feature = "cluster")]
    pub(crate) fn query_plan(
        &self,
        db: &impl Engine,
        args: Args<'_>,
        version: RespVersion,
    ) -> io::Result<crate::search_cluster::query::Plan> {
        self.query_plan_dyn(&crate::engine::DynEngineRef(db), args, version)
    }
    #[cfg(feature = "cluster")]
    #[cold]
    #[inline(never)]
    fn query_plan_dyn(
        &self,
        db: &crate::engine::DynEngineRef<'_>,
        args: Args<'_>,
        version: RespVersion,
    ) -> io::Result<crate::search_cluster::query::Plan> {
        if args.len() < 3 {
            return Err(invalid(
                "ERR wrong number of arguments for 'FT.SEARCH' command",
            ));
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.reload(db)?;
        if !permitted(&state, args) {
            return Err(invalid(
                "NOPERM User does not have the required permissions to query the index",
            ));
        }
        let index = state
            .indices
            .get(state.resolve(args.at(1)))
            .ok_or_else(|| missing(args.at(1)))?;
        let settings = *self.settings.lock().unwrap_or_else(|p| p.into_inner());
        query::cluster_plan(Cursor { a: args, i: 2 }, version, &settings, index.schema())
    }
    /// Read-only admission for a distributed command, before any shard is
    /// contacted. Remote internal execution trusts this originating check.
    #[cfg(feature = "cluster")]
    pub(crate) fn authorize(&self, db: &impl Engine, args: Args<'_>) -> io::Result<bool> {
        self.authorize_dyn(&crate::engine::DynEngineRef(db), args)
    }
    #[cfg(feature = "cluster")]
    #[cold]
    #[inline(never)]
    fn authorize_dyn(
        &self,
        db: &crate::engine::DynEngineRef<'_>,
        args: Args<'_>,
    ) -> io::Result<bool> {
        if args.at(0).eq_ignore_ascii_case(b"FT.CREATE") {
            return Ok(true);
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.reload(db)?;
        Ok(permitted(&state, args))
    }
    pub(super) fn sweep(
        &self,
        db: &impl Engine,
        #[cfg(feature = "replication")] primary: &crate::replication::primary::Primary,
    ) -> io::Result<()> {
        self.sweep_dyn(
            &crate::engine::DynEngineRef(db),
            #[cfg(feature = "replication")]
            primary,
        )
    }
    #[cold]
    #[inline(never)]
    fn sweep_dyn(
        &self,
        db: &crate::engine::DynEngineRef<'_>,
        #[cfg(feature = "replication")] primary: &crate::replication::primary::Primary,
    ) -> io::Result<()> {
        if !db.lazy_expiry_enabled()
            || db
                .search_cache()
                .is_none_or(|cache| cache.generation() == 0)
        {
            return Ok(());
        }
        let Ok(mut state) = self.state.try_lock() else {
            return Ok(());
        };
        state.reload(db)?;
        state.expire(
            db,
            #[cfg(feature = "replication")]
            Some(primary),
        )
    }
    /// Acquire before the storage scope. Ordinary FT commands take these locks
    /// in the same order, so EXEC never waits for a catalog while holding a
    /// keyspace lock that an ordinary query needs.
    pub(super) fn scope(&self, _distributed: bool) -> Scope<'_> {
        Scope {
            state: RefCell::new(self.state.lock().unwrap_or_else(|p| p.into_inner())),
            cursors: &self.cursors,
            settings: &self.settings,
            used: Cell::new(false),
            #[cfg(feature = "cluster")]
            distributed: _distributed,
        }
    }

    pub(super) fn invalidate(&self) {
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = Default::default();
        *self.cursors.lock().unwrap_or_else(|p| p.into_inner()) = Default::default();
    }
}

pub(super) struct Scope<'a> {
    state: RefCell<MutexGuard<'a, catalog::State>>,
    cursors: &'a Mutex<cursor::Cursors>,
    settings: &'a Mutex<config::Settings>,
    used: Cell<bool>,
    #[cfg(feature = "cluster")]
    distributed: bool,
}

impl Scope<'_> {
    /// Calculate block-local replies first, then merge deferred index scans
    /// into the same storage frame as the source and schema changes.
    pub(super) fn finish(&self, db: &impl Engine) -> io::Result<()> {
        if !self.used.get() {
            return Ok(());
        }
        let mut state = self.state.borrow_mut();
        state.reload(db)?;
        if state.pending_scans.is_empty() {
            return Ok(());
        }
        db.index_projection_scope(|read| {
            Ok((
                nazo_state::native::search::order::rescan(
                    read,
                    &state.pending_scans,
                    db.search_indexing_options(),
                )?,
                (),
            ))
        })?;
        state.pending_scans.clear();
        Ok(())
    }

    pub(super) fn run(
        &self,
        db: &impl Engine,
        id: DatabaseId,
        a: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.run_with_budget(
            db,
            id,
            a,
            version,
            out,
            &mut crate::commands::NativeExecution {
                budget: crate::commands::ExecutionBudget::Service,
                sink: None,
            },
        )
    }

    pub(super) fn run_with_budget(
        &self,
        db: &impl Engine,
        id: DatabaseId,
        a: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
        execution: &mut crate::commands::NativeExecution<'_>,
    ) -> io::Result<bool> {
        if !is_command(a.at(0)) {
            return Ok(false);
        }
        #[cfg(feature = "cluster")]
        if self.distributed
            && let Some(message) = crate::search_cluster::blocked_context(a.at(0))
        {
            resp::error(out, &message);
            return Ok(true);
        }
        self.used.set(true);
        run_in(
            &crate::engine::DynEngineRef(db),
            id,
            a,
            version,
            &mut self.state.borrow_mut(),
            self.cursors,
            out,
            #[cfg(feature = "replication")]
            None,
            self.settings,
            None,
            execution,
        )
    }
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        if self.used.get() {
            // A staged view has a temporary shard layout. Retain the same
            // posting objects and failed-load state, but force the next normal
            // query to read the committed store's actual shard generations.
            for index in self.state.get_mut().indices.values_mut() {
                index.invalidate_snapshot();
            }
        }
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn application_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData
    ) || error
        .get_ref()
        .is_some_and(|cause| cause.is::<nazo_state::native::search::QueryTimeout>())
}

pub(crate) fn error_reply(out: &mut Vec<u8>, error: &io::Error) {
    out.push(b'-');
    if !application_error(error) {
        out.extend_from_slice(b"ERR ");
    }
    out.extend(
        error
            .to_string()
            .bytes()
            .map(|c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
    );
    out.extend_from_slice(b"\r\n");
}

fn unknown_argument(raw: &[u8], position: usize) -> io::Error {
    invalid(format!(
        "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}` at position {position} for <main>",
        String::from_utf8_lossy(raw)
    ))
}

fn parse_usize(raw: &[u8]) -> io::Result<usize> {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid("ERR expected positive integer"))
}

struct Cursor<'a> {
    a: Args<'a>,
    i: usize,
}
impl<'a> Cursor<'a> {
    fn get(&mut self) -> io::Result<&'a [u8]> {
        let v = self
            .a
            .get(self.i)
            .ok_or_else(|| invalid("ERR missing command argument"))?;
        self.i += 1;
        Ok(v)
    }
    fn eat(&mut self, name: &[u8]) -> bool {
        if self
            .a
            .get(self.i)
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
        {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn number(&mut self) -> io::Result<usize> {
        parse_usize(self.get()?)
    }
    fn more(&self) -> bool {
        self.i < self.a.len()
    }
    fn end(&self, n: usize) -> io::Result<usize> {
        self.i
            .checked_add(n)
            .filter(|&end| end <= self.a.len())
            .ok_or_else(|| invalid("ERR invalid argument count"))
    }
}
use crate::resp::aggregate_header as header;
/// An empty cache has no catalog to query. A late publication is not
/// permission to acquire the catalog mutex while holding fixed-row locks.
#[cfg(feature = "lua")]
pub(super) fn script_catalog_present(db: &impl Engine) -> bool {
    db.search_cache()
        .is_none_or(|cache| cache.generation() != 0)
}

#[cfg(feature = "lua")]
pub(super) fn script_without_catalog(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) {
    if script_catalog_present(db) {
        resp::error(out, "-TRYAGAIN Search catalog changed during script");
    } else {
        error_reply(
            out,
            &missing(args.at(if args.at(0).eq_ignore_ascii_case(b"FT.CURSOR") {
                2
            } else {
                1
            })),
        );
    }
}

fn catalog_status(out: &mut Vec<u8>, execution: &mut crate::commands::NativeExecution<'_>) {
    #[cfg(feature = "lua")]
    if let Some(emit) = execution.sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::Status(b"OK"));
        return;
    }
    #[cfg(not(feature = "lua"))]
    let _ = execution;
    out.extend_from_slice(resp::OK);
}

pub(crate) fn wire_status_names<'a>(
    out: &mut Vec<u8>,
    v: RespVersion,
    names: impl ExactSizeIterator<Item = &'a [u8]>,
) {
    header(
        out,
        if v == RespVersion::Resp3 { b'~' } else { b'*' },
        names.len(),
    );
    for name in names {
        out.push(b'+');
        out.extend(
            name.iter()
                .map(|&c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
        );
        out.extend_from_slice(b"\r\n");
    }
}

// The bounded projection admits actual borrowed names before any reply allocation.
// Ordinary service calls have no extra traversal.
fn check_name_reply<'a>(
    names: impl IntoIterator<Item = &'a [u8]>,
    count: usize,
    budget: crate::commands::ExecutionBudget,
    status: bool,
) -> io::Result<()> {
    let Some(limits) = budget.reply_limits() else {
        return Ok(());
    };
    let error = || invalid("ERR search reply exceeds budget");
    if count.saturating_add(1) > limits.nodes {
        return Err(error());
    }
    let mut remaining = limits
        .frame_bytes
        .checked_sub(3 + count.checked_ilog10().map_or(1, |n| n as usize + 1))
        .ok_or_else(error)?;
    for name in names {
        if name.len() > limits.value_bytes {
            return Err(error());
        }
        let overhead = if status {
            3
        } else {
            5 + name.len().checked_ilog10().map_or(1, |n| n as usize + 1)
        };
        remaining = remaining
            .checked_sub(name.len().saturating_add(overhead))
            .ok_or_else(error)?;
    }
    Ok(())
}

fn missing(name: &[u8]) -> io::Error {
    invalid(format!(
        "SEARCH_INDEX_NOT_FOUND Index not found: {}",
        String::from_utf8_lossy(name)
    ))
}
fn permitted(state: &catalog::State, args: Args<'_>) -> bool {
    let verb = legacy::canonical(args.at(0));
    if verb.eq_ignore_ascii_case(b"FT.CREATE")
        || !(crate::search_cluster::catalog_command(verb)
            || [
                b"FT.SEARCH".as_slice(),
                b"FT.AGGREGATE",
                b"FT.CURSOR",
                b"FT.GET",
                b"FT.ADD",
                b"FT.SAFEADD",
                b"FT.MGET",
                b"FT.DEL",
                b"FT.TAGVALS",
                b"FT.SPELLCHECK",
                b"FT.ALIASLIST",
                b"FT.EXPLAIN",
                b"FT.EXPLAINCLI",
                b"FT.SYNDUMP",
                b"FT.PROFILE",
                b"FT.HYBRID",
            ]
            .iter()
            .any(|name| verb.eq_ignore_ascii_case(name)))
    {
        return true;
    }
    let name = if verb.eq_ignore_ascii_case(b"FT.ALIASADD")
        || verb.eq_ignore_ascii_case(b"FT.ALIASUPDATE")
        || verb.eq_ignore_ascii_case(b"FT.CURSOR")
    {
        args.get(2)
    } else {
        args.get(1)
    };
    name.and_then(|name| state.indices.get(state.resolve(name)))
        .is_none_or(|index| crate::acl::current_prefixes_allowed(&index.schema().prefixes, 1))
}
#[allow(clippy::too_many_arguments)]
fn execute<E: Engine>(
    db: &E,
    id: DatabaseId,
    a: Args<'_>,
    v: RespVersion,
    state: &mut catalog::State,
    cursors: &Mutex<cursor::Cursors>,
    out: &mut Vec<u8>,
    settings: &Mutex<config::Settings>,
    #[cfg(feature = "replication")] primary: Option<&crate::replication::primary::Primary>,
    shard: Option<&mut crate::search_cluster::query::Batch>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let original = a.at(0);
    let verb = legacy::canonical(original);
    if verb.eq_ignore_ascii_case(b"_FT.DEBUG") {
        debug::command(a, out);
        return Ok(());
    }
    if verb.eq_ignore_ascii_case(b"FT.CONFIG") || verb.eq_ignore_ascii_case(b"_FT.CONFIG") {
        return config::command(
            &mut settings.lock().unwrap_or_else(|p| p.into_inner()),
            db.search_cache(),
            a,
            v,
            out,
        );
    }
    let settings = *settings.lock().unwrap_or_else(|p| p.into_inner());
    if verb.eq_ignore_ascii_case(b"FT.SYNADD") {
        return Err(invalid("No longer supported, use FT.SYNUPDATE"));
    }
    if verb.eq_ignore_ascii_case(b"FT.HYBRID") && a.len() < 7 {
        resp::wrong_arity(out, verb);
        return Ok(());
    }
    if verb.eq_ignore_ascii_case(b"FT.ALIASLIST") && a.len() != 2 {
        resp::wrong_arity(out, verb);
        return Ok(());
    }
    state.reload(db)?;
    if !permitted(state, a) {
        return Err(invalid(
            "NOPERM User does not have the required permissions to query the index",
        ));
    }
    if !db.is_staged() && db.lazy_expiry_enabled() {
        state.expire(
            db,
            #[cfg(feature = "replication")]
            primary,
        )?;
    }
    if verb.eq_ignore_ascii_case(b"FT.CURSOR") {
        return cursor::command(db, id, state, cursors, a, v, out, execution);
    }
    let scan_limits = execution
        .budget
        .collection_work()
        .zip(execution.budget.max_value_bytes());
    if let Some((_, bytes)) = scan_limits
        && [
            b"FT.CREATE".as_slice(),
            b"FT.ALTER",
            b"FT.DROP",
            b"FT.DROPINDEX",
            b"FT.SYNUPDATE",
            b"FT.DICTADD",
            b"FT.DICTDEL",
            b"FT.ALIASADD",
            b"FT.ALIASDEL",
            b"FT.ALIASUPDATE",
        ]
        .iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
    {
        state.check_mutation_size(a, bytes)?;
    }
    if language::dictionary(db, a, v, state, out, execution)? {
        return Ok(());
    }
    if verb.eq_ignore_ascii_case(b"FT._LIST") {
        if a.len() != 1 {
            return Err(invalid(
                "ERR wrong number of arguments for 'ft._list' command",
            ));
        }
        check_name_reply(
            state.indices.keys().map(Vec::as_slice),
            state.indices.len(),
            execution.budget,
            true,
        )?;
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            let names: Vec<_> = state.indices.keys().map(Vec::as_slice).collect();
            emit(out, crate::engine::ReadReply::SearchStatusNames(&names));
            return Ok(());
        }
        wire_status_names(out, v, state.indices.keys().map(Vec::as_slice));
    } else {
        let Some(name) = a.get(1) else {
            resp::wrong_arity(out, verb);
            return Ok(());
        };
        if verb.eq_ignore_ascii_case(b"FT.CREATE") {
            if original.eq_ignore_ascii_case(b"FT._CREATEIFNX") && state.indices.contains_key(name)
            {
                catalog_status(out, execution);
                return Ok(());
            }
            if id.0 != 0 {
                return Err(invalid("Cannot create index on db != 0"));
            }
            if state.indices.contains_key(name) {
                return Err(invalid("SEARCH_INDEX_EXISTS Index already exists"));
            }
            let mut index = SearchIndex::new(definition::parse(name, Cursor { a, i: 2 })?)?;
            let aliases = state.aliases.clone();
            state.save(
                db,
                Some((name, index.schema())),
                None,
                &aliases,
                catalog::SaveOptions {
                    scan_limits,
                    scan: if index.schema().options.skip_initial_scan {
                        catalog::Scan::Skip
                    } else {
                        catalog::Scan::Auto
                    },
                    ..Default::default()
                },
            )?;
            if scan_limits.is_none() {
                index.refresh(|s, visit| db.index_snapshot(s, visit))?;
            }
            state.indices.insert(name.to_vec(), index);
            catalog_status(out, execution);
        } else if verb.eq_ignore_ascii_case(b"FT.DROPINDEX")
            || verb.eq_ignore_ascii_case(b"FT.DROP")
        {
            let canonical = state.resolve(name).to_vec();
            if !state.indices.contains_key(&canonical) {
                if original.eq_ignore_ascii_case(b"FT._DROPIFX")
                    || original.eq_ignore_ascii_case(b"FT._DROPINDEXIFX")
                {
                    catalog_status(out, execution);
                    return Ok(());
                }
                return Err(missing(name));
            }
            let legacy_drop = verb.eq_ignore_ascii_case(b"FT.DROP");
            let delete_documents = if let Some(option) = a.get(2) {
                if option.eq_ignore_ascii_case(b"_FORCEKEEPDOCS") {
                    false
                } else if option.eq_ignore_ascii_case(if legacy_drop { b"KEEPDOCS" } else { b"DD" })
                {
                    !legacy_drop
                } else {
                    return Err(invalid("SEARCH_ARG_UNRECOGNIZED Unknown argument"));
                }
            } else {
                legacy_drop
            };
            let mut aliases = state.aliases.clone();
            aliases.retain(|_, v| *v != canonical);
            state.save(
                db,
                None,
                Some(&canonical),
                &aliases,
                catalog::SaveOptions {
                    scan_limits,
                    delete_documents: delete_documents.then_some(id),
                    ..Default::default()
                },
            )?;
            state.indices.remove(&canonical);
            #[cfg(feature = "replication")]
            crate::replication::effects::drop_index(&canonical);
            state.aliases = aliases;
            catalog_status(out, execution);
        } else if verb.eq_ignore_ascii_case(b"FT.ALIASADD")
            || verb.eq_ignore_ascii_case(b"FT.ALIASUPDATE")
            || verb.eq_ignore_ascii_case(b"FT.ALIASDEL")
        {
            let mut aliases = state.aliases.clone();
            if verb.eq_ignore_ascii_case(b"FT.ALIASDEL") {
                if a.len() != 2 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                if aliases.remove(name).is_none() {
                    if state.indices.contains_key(name) {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Alias does not belong to provided spec",
                        ));
                    }
                    if original.eq_ignore_ascii_case(b"FT._ALIASDELIFX") {
                        catalog_status(out, execution);
                        return Ok(());
                    }
                    return Err(invalid("Alias does not exist"));
                }
            } else {
                if a.len() != 3 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                let target = a.at(2);
                if !state.indices.contains_key(target) {
                    if aliases.contains_key(target)
                        || original.eq_ignore_ascii_case(b"FT._ALIASADDIFNX")
                    {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Unknown index name (or name is an alias itself)",
                        ));
                    }
                    return Err(missing(target));
                }
                if state.indices.contains_key(name) {
                    if verb.eq_ignore_ascii_case(b"FT.ALIASUPDATE") {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Alias does not belong to provided spec",
                        ));
                    }
                    return Err(invalid(
                        "SEARCH_ALIAS_CONFLICT Alias conflicts with an existing index name",
                    ));
                }
                if verb.eq_ignore_ascii_case(b"FT.ALIASADD")
                    && let Some(existing) = aliases.get(name)
                {
                    if original.eq_ignore_ascii_case(b"FT._ALIASADDIFNX") && existing == target {
                        catalog_status(out, execution);
                        return Ok(());
                    }
                    return Err(invalid("SEARCH_INDEX_EXISTS Alias already exists"));
                }
                aliases.insert(name.to_vec(), target.to_vec());
            }
            state.save(
                db,
                None,
                None,
                &aliases,
                catalog::SaveOptions {
                    scan_limits,
                    scan: catalog::Scan::Skip,
                    ..Default::default()
                },
            )?;
            state.aliases = aliases;
            catalog_status(out, execution);
        } else {
            let canonical = state.resolve(name).to_vec();
            state.touch(&canonical);
            if ![
                b"FT.SEARCH".as_slice(),
                b"FT.AGGREGATE",
                b"FT.PROFILE",
                b"FT.HYBRID",
            ]
            .iter()
            .any(|query| verb.eq_ignore_ascii_case(query))
                && let Some(index) = state.indices.get(&canonical)
            {
                index.observe_admin();
            }
            if verb.eq_ignore_ascii_case(b"FT.ADD") || verb.eq_ignore_ascii_case(b"FT.SAFEADD") {
                if !state.indices.contains_key(&canonical) {
                    return Err(missing(name));
                }
                return legacy_add::execute(db, id, state, &canonical, a, out, execution);
            }
            if verb.eq_ignore_ascii_case(b"FT.ALIASLIST") {
                if !state.indices.contains_key(name) {
                    return Err(missing(name));
                }
                if execution
                    .budget
                    .collection_work()
                    .is_some_and(|work| state.aliases.len() > work)
                {
                    return Err(invalid("ERR script alias enumeration exceeds work budget"));
                }
                let aliases: Vec<_> = state
                    .aliases
                    .iter()
                    .filter(|(_, target)| target.as_slice() == name)
                    .map(|(alias, _)| alias)
                    .collect();
                check_name_reply(
                    aliases.iter().map(|alias| alias.as_slice()),
                    aliases.len(),
                    execution.budget,
                    false,
                )?;
                #[cfg(feature = "lua")]
                if let Some(emit) = execution.sink.as_deref_mut() {
                    let aliases: Vec<_> = aliases
                        .into_iter()
                        .map(|alias| Some(alias.as_slice()))
                        .collect();
                    emit(out, crate::engine::ReadReply::Set(&aliases));
                    return Ok(());
                }
                header(
                    out,
                    if v == RespVersion::Resp3 { b'~' } else { b'*' },
                    aliases.len(),
                );
                for alias in aliases {
                    resp::bulk(out, Some(alias));
                }
                return Ok(());
            }
            let index = state
                .indices
                .get_mut(&canonical)
                .ok_or_else(|| missing(name))?;
            if verb.eq_ignore_ascii_case(b"FT.SYNUPDATE") {
                if a.len() < 4 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                let skip_scan = a.at(3).eq_ignore_ascii_case(b"SKIPINITIALSCAN");
                let mut schema = index.schema().clone();
                let group = a.at(2);
                let terms = if let Some((_, terms)) =
                    schema.synonyms.iter_mut().find(|(id, _)| id == group)
                {
                    terms
                } else {
                    &mut schema.synonyms.push_mut((group.to_vec(), Vec::new())).1
                };
                for term in a.tail(if skip_scan { 4 } else { 3 }) {
                    let term = term.to_ascii_lowercase();
                    if !terms.contains(&term) {
                        terms.push(term);
                    }
                }
                let replacement = SearchIndex::new(schema)?;
                let aliases = state.aliases.clone();
                state.save(
                    db,
                    Some((&canonical, replacement.schema())),
                    Some(&canonical),
                    &aliases,
                    catalog::SaveOptions {
                        scan_limits,
                        scan: if skip_scan {
                            catalog::Scan::Skip
                        } else {
                            catalog::Scan::Force
                        },
                        ..Default::default()
                    },
                )?;
                let previous = state.indices.remove(&canonical).unwrap();
                let mut replacement = replacement;
                replacement.retain_documents(previous);
                state.indices.insert(canonical, replacement);
                catalog_status(out, execution);
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.SYNDUMP") {
                if a.len() != 2 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                language::syndump(index, v, out, execution)?;
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.ALTER") {
                let mut c = Cursor { a, i: 2 };
                let skip_scan = c.eat(b"SKIPINITIALSCAN");
                if !c.eat(b"SCHEMA") || !c.eat(b"ADD") {
                    return Err(invalid("ERR expected SCHEMA ADD"));
                }
                if original.eq_ignore_ascii_case(b"FT._ALTERIFNX") {
                    let position = if a
                        .get(c.i + 1)
                        .is_some_and(|word| word.eq_ignore_ascii_case(b"AS"))
                    {
                        c.i + 2
                    } else {
                        c.i
                    };
                    if a.get(position).is_some_and(|field| {
                        index
                            .schema()
                            .fields
                            .iter()
                            .any(|existing| existing.name == field)
                    }) {
                        catalog_status(out, execution);
                        return Ok(());
                    }
                }
                let mut schema = index.schema().clone();
                definition::fields(&canonical, &mut c, &mut schema)?;
                let replacement = SearchIndex::new(schema)?;
                let aliases = state.aliases.clone();
                state.save(
                    db,
                    Some((&canonical, replacement.schema())),
                    Some(&canonical),
                    &aliases,
                    catalog::SaveOptions {
                        scan_limits,
                        scan: if skip_scan {
                            catalog::Scan::Skip
                        } else {
                            catalog::Scan::Auto
                        },
                        ..Default::default()
                    },
                )?;
                let previous = state.indices.remove(&canonical).unwrap();
                let mut replacement = replacement;
                replacement.retain_documents(previous);
                state.indices.insert(canonical, replacement);
                catalog_status(out, execution);
                return Ok(());
            }
            index.refresh(|s, visit| db.index_snapshot(s, visit))?;
            let garbage = index.take_stale_sources();
            if !garbage.is_empty() {
                db.index_projection_scope(|read| {
                    let now = crate::engine::clock()
                        .sample_at(read.command_time())
                        .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as u64);
                    Ok((
                        nazo_state::native::search::order::collect_garbage(read, &garbage, now)?,
                        (),
                    ))
                })?;
            }
            if index.calibration_dirty() {
                let aliases = state.aliases.clone();
                if let Err(e) = state.save(
                    db,
                    None,
                    None,
                    &aliases,
                    catalog::SaveOptions {
                        scan_limits,
                        ..Default::default()
                    },
                ) {
                    *state = Default::default();
                    return Err(e);
                }
            }
            if verb.eq_ignore_ascii_case(b"FT.SPELLCHECK") {
                return language::spell(
                    state.indices.get(&canonical).unwrap(),
                    &state.dictionaries,
                    Cursor { a, i: 2 },
                    v,
                    out,
                    execution,
                );
            }
            let instance = state.instance(&canonical).unwrap();
            let index = state.indices.get_mut(&canonical).unwrap();
            index.calibration_saved();
            if legacy::execute(db, id, index, a, v, out, execution)? {
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.INFO") {
                if a.len() != 2 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                let (global_cursors, index_cursors) = cursors
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .statistics(&canonical, instance);
                let context = info::Context {
                    global_cursors,
                    index_cursors,
                    cursor_limit: settings.cursor_limit,
                };
                #[cfg(feature = "lua")]
                if execution.sink.is_some() || execution.budget.reply_limits().is_some() {
                    let mut page = Some(info::bounded_page(
                        index,
                        &canonical,
                        context,
                        v,
                        execution.budget,
                    )?);
                    let read = crate::engine::ReadReply::SearchProjection(&mut page);
                    if let Some(emit) = execution.sink.as_deref_mut() {
                        emit(out, read);
                    } else {
                        read.append(out, v);
                    }
                    return Ok(());
                }
                info::write(index, &canonical, context, v, out);
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.TAGVALS") {
                if a.len() != 3 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                let tags = index.tags_bounded(
                    a.at(2),
                    execution.budget.reply_items().unwrap_or(usize::MAX),
                )?;
                check_name_reply(tags.iter().copied(), tags.len(), execution.budget, false)?;
                #[cfg(feature = "lua")]
                if let Some(emit) = execution.sink.as_deref_mut() {
                    let tags: Vec<_> = tags.into_iter().map(Some).collect();
                    emit(out, crate::engine::ReadReply::Set(&tags));
                    return Ok(());
                }
                header(
                    out,
                    if v == RespVersion::Resp3 { b'~' } else { b'*' },
                    tags.len(),
                );
                for tag in tags {
                    resp::bulk(out, Some(tag));
                }
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.PROFILE") {
                profile::execute(
                    db,
                    id,
                    index,
                    Cursor { a, i: 2 },
                    v,
                    out,
                    &settings,
                    execution,
                )?;
            } else if verb.eq_ignore_ascii_case(b"FT.EXPLAIN")
                || verb.eq_ignore_ascii_case(b"FT.EXPLAINCLI")
            {
                query::explain(
                    index,
                    Cursor { a, i: 2 },
                    verb.eq_ignore_ascii_case(b"FT.EXPLAINCLI"),
                    out,
                    &settings,
                    execution,
                )?;
            } else if verb.eq_ignore_ascii_case(b"FT.HYBRID") {
                hybrid::execute_with_budget(
                    db,
                    id,
                    index,
                    Cursor { a, i: 2 },
                    v,
                    out,
                    &settings,
                    None,
                    execution,
                )?;
            } else if verb.eq_ignore_ascii_case(b"FT.AGGREGATE") {
                if let Some(batch) = shard {
                    return distributed::shard(
                        db,
                        id,
                        index,
                        Cursor { a, i: 2 },
                        &settings,
                        batch.deadline,
                        out,
                    );
                }
                let result = aggregate::execute_with_budget(
                    db,
                    id,
                    index,
                    Cursor { a, i: 2 },
                    &settings,
                    None,
                    execution.budget,
                )?;
                cursor::start(
                    cursor::Context { db, id, index },
                    cursors,
                    &canonical,
                    instance,
                    result,
                    v,
                    out,
                    execution,
                )?;
            } else {
                if let Some(batch) = shard {
                    query::execute_shard(
                        db,
                        id,
                        index,
                        Cursor { a, i: 2 },
                        v,
                        out,
                        &settings,
                        batch,
                    )?;
                } else {
                    query::execute_with_budget(
                        db,
                        id,
                        index,
                        Cursor { a, i: 2 },
                        v,
                        out,
                        &settings,
                        execution,
                    )?;
                }
            }
        }
    }
    Ok(())
}
pub(super) fn is_command(verb: &[u8]) -> bool {
    (verb.first().is_some_and(|c| c.eq_ignore_ascii_case(&b'F'))
        || verb.eq_ignore_ascii_case(b"_FT.CONFIG")
        || verb.eq_ignore_ascii_case(b"_FT.DEBUG"))
        && [
            b"FT.CREATE".as_slice(),
            b"FT.CONFIG",
            b"_FT.CONFIG",
            b"_FT.DEBUG",
            b"FT._CREATEIFNX",
            b"FT._ALTERIFNX",
            b"FT._DROPINDEXIFX",
            b"FT._DROPIFX",
            b"FT._ALIASADDIFNX",
            b"FT._ALIASDELIFX",
            b"FT.DROP",
            b"FT.DROPINDEX",
            b"FT._LIST",
            b"FT.SEARCH",
            b"FT.EXPLAIN",
            b"FT.EXPLAINCLI",
            b"FT.PROFILE",
            b"FT.AGGREGATE",
            b"FT.HYBRID",
            b"FT.CURSOR",
            b"FT.DICTADD",
            b"FT.DICTDEL",
            b"FT.DICTDUMP",
            b"FT.SYNUPDATE",
            b"FT.SYNADD",
            b"FT.GET",
            b"FT.ADD",
            b"FT.SAFEADD",
            b"FT.MGET",
            b"FT.DEL",
            b"FT.SYNDUMP",
            b"FT.SPELLCHECK",
            b"FT.ALIASADD",
            b"FT.ALIASDEL",
            b"FT.ALIASUPDATE",
            b"FT.ALIASLIST",
            b"FT.TAGVALS",
            b"FT.INFO",
            b"FT.ALTER",
        ]
        .iter()
        .any(|s| verb.eq_ignore_ascii_case(s))
}

pub(super) fn canonical_command(name: &[u8]) -> &[u8] {
    legacy::canonical(name)
}

pub(super) fn valid_queue_arity(a: Args<'_>) -> bool {
    let Some((_, row)) = crate::commands::acl_metadata(a) else {
        return false;
    };
    let arity = row.arity;
    a.len() >= arity.unsigned_abs() as usize && (arity < 0 || a.len() == arity as usize)
}

pub(super) fn wrong_arity(a: Args<'_>, out: &mut Vec<u8>) {
    let name = crate::commands::acl_metadata(a).map_or(a.at(0), |(name, _)| name.as_bytes());
    resp::wrong_arity(out, name);
}

pub(super) fn run(
    db: &impl Engine,
    id: DatabaseId,
    a: Args<'_>,
    version: RespVersion,
    catalog: &Catalog,
    out: &mut Vec<u8>,
    #[cfg(feature = "replication")] primary: &crate::replication::primary::Primary,
) -> io::Result<bool> {
    if !is_command(a.at(0)) {
        return Ok(false);
    }
    let mut state = catalog.state.lock().unwrap_or_else(|p| p.into_inner());
    run_in(
        &crate::engine::DynEngineRef(db),
        id,
        a,
        version,
        &mut state,
        &catalog.cursors,
        out,
        #[cfg(feature = "replication")]
        Some(primary),
        &catalog.settings,
        None,
        &mut crate::commands::NativeExecution {
            budget: crate::commands::ExecutionBudget::Service,
            sink: None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
#[cfg(feature = "cluster")]
pub(crate) fn run_shard(
    db: &impl Engine,
    id: DatabaseId,
    args: Args<'_>,
    version: RespVersion,
    catalog: &Catalog,
    out: &mut Vec<u8>,
    #[cfg(feature = "replication")] primary: &crate::replication::primary::Primary,
    batch: &mut crate::search_cluster::query::Batch,
) -> io::Result<()> {
    let mut state = catalog.state.lock().unwrap_or_else(|p| p.into_inner());
    run_in(
        &crate::engine::DynEngineRef(db),
        id,
        args,
        version,
        &mut state,
        &catalog.cursors,
        out,
        #[cfg(feature = "replication")]
        Some(primary),
        &catalog.settings,
        Some(batch),
        &mut crate::commands::NativeExecution {
            budget: crate::commands::ExecutionBudget::Service,
            sink: None,
        },
    )?;
    Ok(())
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_in(
    db: &crate::engine::DynEngineRef<'_>,
    id: DatabaseId,
    a: Args<'_>,
    version: RespVersion,
    state: &mut catalog::State,
    cursors: &Mutex<cursor::Cursors>,
    out: &mut Vec<u8>,
    #[cfg(feature = "replication")] primary: Option<&crate::replication::primary::Primary>,
    settings: &Mutex<config::Settings>,
    mut shard: Option<&mut crate::search_cluster::query::Batch>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<bool> {
    if !valid_queue_arity(a) {
        wrong_arity(a, out);
        return Ok(true);
    }
    if !legacy::valid_arity(a, out) {
        return Ok(true);
    }
    // Search metadata and document identities use physical keys. The service
    // publication sink must not introduce another logical database mapping.
    #[cfg(feature = "replication")]
    let effects = crate::replication::effects::Command::begin_enabled(
        db,
        id.0,
        a,
        db.replication_active() || primary.is_some_and(|p| p.active()),
    );
    #[cfg(feature = "replication")]
    let effect_start = out.len();
    let tracking = db
        .is_staged()
        .then(|| crate::client::tracking::read(a, true));
    let result = (|| {
        let start = out.len();
        let mut retries = 0;
        while let Err(e) = execute(
            db,
            id,
            a,
            version,
            state,
            cursors,
            out,
            settings,
            #[cfg(feature = "replication")]
            primary,
            shard.as_deref_mut(),
            execution,
        ) {
            out.truncate(start);
            if e.kind() == io::ErrorKind::WouldBlock {
                if retries == 8 {
                    resp::error(out, "-TRYAGAIN Search catalog modified concurrently");
                    break;
                }
                retries += 1;
                continue;
            }
            if !application_error(&e) {
                return Err(e);
            }
            error_reply(out, &e);
            break;
        }
        Ok(true)
    })();
    if let Some(tracking) = tracking {
        tracking.finish(result.is_ok());
    }
    #[cfg(feature = "replication")]
    if result.is_ok() {
        effects.finish_to(db, id.0, a, &out[effect_start..], primary);
    }
    result
}
