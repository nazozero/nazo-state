//! Cursor results are bounded, idle-expiring snapshots independent of RESP
//! negotiation. A full final page requires one subsequent exhaustion read.
use super::{
    Cursor,
    aggregate::{self, Results, Values},
    catalog::State,
    invalid, missing, parse_usize,
};
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Page {
    index: Vec<u8>,
    instance: (u64, u64),
    rows: VecDeque<Values>,
    count: usize,
    idle: Duration,
    deadline: Instant,
}
#[derive(Default)]
pub(super) struct Cursors {
    pages: BTreeMap<u64, Page>,
    serial: u64,
}
impl Cursors {
    fn expire(&mut self) -> usize {
        let old = self.pages.len();
        let now = Instant::now();
        self.pages.retain(|_, v| v.deadline > now);
        old - self.pages.len()
    }
    fn bytes(&self) -> usize {
        self.pages
            .values()
            .flat_map(|p| p.rows.iter())
            .map(size)
            .sum()
    }
    fn emit(
        &mut self,
        id: u64,
        total: usize,
        count: Option<usize>,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let p = self
            .pages
            .get_mut(&id)
            .ok_or_else(|| invalid("Cursor does not exist"))?;
        let count = count.unwrap_or(p.count);
        if count == 0 {
            return Err(invalid("ERR cursor count must be positive"));
        }
        let done = p.rows.len() < count;
        let values = p.rows.iter().take(count).cloned().collect::<Vec<_>>();
        out.extend_from_slice(b"*2\r\n");
        aggregate::emit(&values, total, v, out)?;
        resp::int(out, if done { 0 } else { id as i64 });
        p.rows.drain(..values.len());
        p.deadline = Instant::now() + p.idle;
        if done {
            self.pages.remove(&id);
        }
        Ok(())
    }
}
fn size(row: &Values) -> usize {
    row.iter().map(|(k, v)| 64 + k.len() + v.size()).sum()
}
pub(super) fn start(
    cursors: &Mutex<Cursors>,
    name: &[u8],
    instance: (u64, u64),
    result: Results,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let Some(page) = result.page else {
        return aggregate::emit(&result.rows, result.total, v, out);
    };
    let mut cursors = cursors.lock().unwrap_or_else(|p| p.into_inner());
    cursors.expire();
    if cursors.pages.len() >= 128
        || cursors
            .bytes()
            .saturating_add(result.rows.iter().map(size).sum::<usize>())
            > 128 * 1024 * 1024
    {
        return Err(invalid("ERR cursor capacity exceeded"));
    }
    let id = cursors.serial.wrapping_add(1).max(1);
    cursors.serial = id;
    cursors.pages.insert(
        id,
        Page {
            index: name.to_vec(),
            instance,
            rows: result.rows.into(),
            count: page.count,
            idle: page.idle,
            deadline: Instant::now() + page.idle,
        },
    );
    if let Err(e) = cursors.emit(id, result.total, None, v, out) {
        cursors.pages.remove(&id);
        return Err(e);
    }
    Ok(())
}
pub(super) fn command(
    state: &State,
    cursors: &Mutex<Cursors>,
    instance: (u64, u64),
    a: Args<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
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
    let name = state.resolve(a.at(2));
    if !state.indices.contains_key(name) {
        return Err(missing(a.at(2)));
    }
    let id = parse_usize(a.at(3))? as u64;
    let mut cursors = cursors.lock().unwrap_or_else(|p| p.into_inner());
    if a.at(1).eq_ignore_ascii_case(b"GC") {
        if a.len() != 4 || id != 0 {
            return Err(invalid("ERR cursor GC expects zero"));
        }
        let n = cursors.expire();
        resp::int(out, n as i64);
        return Ok(());
    }
    cursors.expire();
    cursors
        .pages
        .retain(|_, page| page.instance.1 == instance.1);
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
        cursors.pages.remove(&id);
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
    if page.instance.0 != instance.0 {
        cursors.pages.remove(&id);
        return Err(invalid(
            "SEARCH_INDEX_DROPPED_BG The index was dropped while the cursor was idle",
        ));
    }
    cursors.emit(id, 0, count, v, out)
}
