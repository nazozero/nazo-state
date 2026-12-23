//! Bounded, idle-expiring pipelines. Materialized rows survive mutations;
//! downstream document loaders resume against the current command's database.
use super::{
    Cursor,
    aggregate::{self, Continuation, Results},
    catalog::State,
    invalid, missing, parse_usize,
};
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use std::{
    collections::BTreeMap,
    io,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Page {
    index: Vec<u8>,
    instance: (u64, u64),
    continuation: Continuation,
    count: usize,
    idle: Duration,
    deadline: Instant,
    bytes: usize,
    prefix_expansions_limited: bool,
}
pub(super) struct Context<'a, E> {
    pub db: &'a E,
    pub id: nazo_state::DatabaseId,
    pub index: &'a nazo_state::native::search::SearchIndex,
}
type Counts = BTreeMap<Vec<u8>, (u64, usize)>;
#[derive(Default)]
pub(super) struct Cursors {
    pages: BTreeMap<u64, Page>,
    counts: Counts,
    bytes: usize,
    epoch: Option<u64>,
    next_expiry: Option<Instant>,
    serial: u64,
}
fn unaccount(counts: &mut Counts, bytes: &mut usize, page: &Page) {
    *bytes -= page.bytes;
    if let Some((instance, count)) = counts.get_mut(&page.index)
        && *instance == page.instance.0
    {
        *count -= 1;
        if *count == 0 {
            counts.remove(&page.index);
        }
    }
}
impl Cursors {
    pub(super) fn statistics(&mut self, name: &[u8], instance: (u64, u64)) -> (usize, usize) {
        self.enter_epoch(instance.1);
        self.expire();
        let index = self
            .counts
            .get(name)
            .filter(|entry| entry.0 == instance.0)
            .map_or(0, |entry| entry.1);
        (self.pages.len(), index)
    }
    fn enter_epoch(&mut self, epoch: u64) {
        if self.epoch != Some(epoch) {
            self.pages.clear();
            self.counts.clear();
            self.bytes = 0;
            self.next_expiry = None;
            self.epoch = Some(epoch);
        }
    }

    fn remove(&mut self, id: u64) {
        if let Some(page) = self.pages.remove(&id) {
            unaccount(&mut self.counts, &mut self.bytes, &page);
        }
    }

    fn expire(&mut self) -> usize {
        let now = Instant::now();
        if self.next_expiry.is_none_or(|deadline| deadline > now) {
            return 0;
        }
        let old = self.pages.len();
        let mut next = None;
        let counts = &mut self.counts;
        let bytes = &mut self.bytes;
        self.pages.retain(|_, page| {
            if page.deadline <= now {
                unaccount(counts, bytes, page);
                false
            } else {
                next = Some(next.map_or(page.deadline, |value: Instant| value.min(page.deadline)));
                true
            }
        });
        self.next_expiry = next;
        old - self.pages.len()
    }
    fn emit(
        &mut self,
        context: Context<'_, impl Engine>,
        id: u64,
        count: Option<usize>,
        v: RespVersion,
        out: &mut Vec<u8>,
        execution: &mut crate::commands::NativeExecution<'_>,
    ) -> io::Result<()> {
        let p = self
            .pages
            .get_mut(&id)
            .ok_or_else(|| invalid("Cursor does not exist"))?;
        let count = count.unwrap_or(p.count);
        if count == 0 {
            return Err(invalid("ERR cursor count must be positive"));
        }
        let before = p.continuation.size();
        let result = p.continuation.read(
            context.db,
            context.id,
            context.index,
            count,
            execution.budget.script(),
        );
        let emitted = before - p.continuation.size();
        p.bytes -= emitted;
        self.bytes -= emitted;
        let (values, total, done) = result?;
        aggregate::emit_page(
            values,
            total,
            p.prefix_expansions_limited,
            Some(if done { 0 } else { id }),
            v,
            out,
            execution,
        )?;
        p.deadline = Instant::now() + p.idle;
        self.next_expiry = Some(
            self.next_expiry
                .map_or(p.deadline, |old| old.min(p.deadline)),
        );
        if done {
            self.remove(id);
        }
        Ok(())
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    context: Context<'_, impl Engine>,
    cursors: &Mutex<Cursors>,
    name: &[u8],
    instance: (u64, u64),
    result: Results,
    v: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let Some(page) = result.page else {
        return aggregate::emit_page(
            result.rows,
            result.total,
            result.prefix_expansions_limited,
            None,
            v,
            out,
            execution,
        );
    };
    let mut cursors = cursors.lock().unwrap_or_else(|p| p.into_inner());
    cursors.enter_epoch(instance.1);
    cursors.expire();
    if page.index_limit == 0
        || cursors
            .counts
            .get(name)
            .is_some_and(|&(id, count)| id == instance.0 && count >= page.index_limit)
    {
        return Err(invalid(format!(
            "SEARCH_LIMIT_OVER INDEX_CURSOR_LIMIT of {} has been reached for an index",
            page.index_limit
        )));
    }
    let continuation = result
        .continuation
        .ok_or_else(|| invalid("ERR cursor continuation is absent"))?;
    let bytes =
        continuation.size() + std::mem::size_of::<Page>() + 64 + name.len().saturating_mul(2);
    if cursors.bytes.saturating_add(bytes) > 128 * 1024 * 1024 {
        return Err(invalid("ERR cursor capacity exceeded"));
    }
    match cursors.counts.get_mut(name) {
        Some((id, count)) if *id == instance.0 => *count += 1,
        Some(count) => *count = (instance.0, 1),
        None => {
            cursors.counts.insert(name.to_vec(), (instance.0, 1));
        }
    }
    cursors.bytes += bytes;
    let id = cursors.serial.wrapping_add(1).max(1);
    cursors.serial = id;
    let deadline = Instant::now() + page.idle;
    cursors.next_expiry = Some(
        cursors
            .next_expiry
            .map_or(deadline, |old| old.min(deadline)),
    );
    cursors.pages.insert(
        id,
        Page {
            index: name.to_vec(),
            instance,
            continuation,
            count: page.count,
            idle: page.idle,
            deadline,
            bytes,
            prefix_expansions_limited: result.prefix_expansions_limited,
        },
    );
    if let Err(e) = cursors.emit(context, id, None, v, out, execution) {
        cursors.remove(id);
        return Err(e);
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(super) fn command(
    db: &impl Engine,
    database: nazo_state::DatabaseId,
    state: &mut State,
    cursors: &Mutex<Cursors>,
    a: Args<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    if a.len() < 4 {
        let name = match a.get(1) {
            Some(verb) if verb.eq_ignore_ascii_case(b"READ") => b"FT.CURSOR|READ".as_slice(),
            Some(verb) if verb.eq_ignore_ascii_case(b"DEL") => b"FT.CURSOR|DEL",
            Some(verb) if verb.eq_ignore_ascii_case(b"GC") => b"FT.CURSOR|GC",
            _ => a.at(0),
        };
        resp::wrong_arity(out, name);
        return Ok(());
    }
    let name = state.resolve(a.at(2)).to_vec();
    let instance = state.instance(&name).ok_or_else(|| missing(a.at(2)))?;
    let id = parse_usize(a.at(3))? as u64;
    let mut cursors = cursors.lock().unwrap_or_else(|p| p.into_inner());
    cursors.enter_epoch(instance.1);
    if a.at(1).eq_ignore_ascii_case(b"GC") {
        if a.len() != 4 || id != 0 {
            return Err(invalid("ERR cursor GC expects zero"));
        }
        let n = cursors.expire();
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Integer(n as i64));
            return Ok(());
        }
        resp::int(out, n as i64);
        return Ok(());
    }
    cursors.expire();
    let page = cursors
        .pages
        .get(&id)
        .filter(|p| p.index == name)
        .ok_or_else(|| {
            if a.at(1).eq_ignore_ascii_case(b"READ") {
                invalid(format!("Cursor not found, id: {id}"))
            } else {
                invalid("Cursor does not exist")
            }
        })?;
    if a.at(1).eq_ignore_ascii_case(b"DEL") {
        if a.len() != 4 {
            resp::wrong_arity(out, b"FT.CURSOR|DEL");
            return Ok(());
        }
        let _ = page;
        cursors.remove(id);
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Status(b"OK"));
            return Ok(());
        }
        out.extend_from_slice(resp::OK);
        return Ok(());
    }
    if !a.at(1).eq_ignore_ascii_case(b"READ") {
        return Err(invalid("ERR unknown cursor subcommand"));
    }
    let mut c = Cursor { a, i: 4 };
    let count = if c.eat(b"COUNT") {
        Some(c.number()?)
    } else {
        None
    };
    if c.more() {
        return Err(invalid("ERR excess cursor arguments"));
    }
    if count == Some(0) {
        return Err(invalid("ERR cursor count must be positive"));
    }
    if page.instance.0 != instance.0 {
        cursors.remove(id);
        return Err(invalid(
            "SEARCH_INDEX_DROPPED_BG The index was dropped while the cursor was idle",
        ));
    }
    let index = state.indices.get_mut(&name).unwrap();
    index.refresh(|stamps, visit| db.index_snapshot(stamps, visit))?;
    index.enable_document_lookup()?;
    let result = cursors.emit(
        Context {
            db,
            id: database,
            index,
        },
        id,
        count,
        v,
        out,
        execution,
    );
    if result.is_err() {
        cursors.remove(id);
    }
    result
}
