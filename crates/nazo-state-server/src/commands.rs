//! Translate wire arguments and replies; all data operations run in the native API.
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error, int},
    resp_codec::RespVersion,
};
use nazo_state::{
    Change, EntryRef,
    native::{Native, NativeBackend, StreamRange},
};
use std::io;
use std::time::{Duration, Instant};
#[cfg(test)]
#[path = "../tests/unit/commands/adapter_tests.rs"]
mod adapter_tests;
mod array;
mod bitmap;
pub(crate) mod bless;
mod catalog;
mod collections;
fn write_range_offset(arg: &[u8]) -> io::Result<usize> {
    usize::try_from(integer::<i64>(arg)?).map_err(|_| invalid("ERR offset is out of range"))
}

fn setbit(
    db: &Native<impl NativeBackend>,
    args: Args<'_>,
    out: &mut Vec<u8>,
    limit: usize,
) -> io::Result<()> {
    let offset = bitmap::offset(args.at(2), limit)?;
    let bit = match args.at(3) {
        b"0" => false,
        b"1" => true,
        _ => return Err(invalid("ERR bit is not an integer or out of range")),
    };
    let limit = if crate::replay::replaying() {
        usize::MAX
    } else {
        limit
    };
    let previous = db.setbit_bounded(args.at(1), offset, bit, limit)?;
    int(out, i64::from(previous));
    Ok(())
}

#[cfg(feature = "lua")]
pub(crate) fn lua_setbit(
    engine: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    setbit(
        &Native::new(&Adapter(engine)),
        args,
        out,
        engine
            .bitmap_max_bytes()
            .min(crate::script_budget::SCRIPT_VALUE_BYTES),
    )
}

#[cfg(feature = "lua")]
pub(crate) fn lua_string_write(
    engine: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let (offset, value) = if args.at(0).eq_ignore_ascii_case(b"APPEND") {
        (None, args.at(2))
    } else {
        (Some(write_range_offset(args.at(2))?), args.at(3))
    };
    let len = Native::new(&Adapter(engine)).write_range_bounded(
        args.at(1),
        offset,
        value,
        crate::script_budget::SCRIPT_VALUE_BYTES,
    )?;
    int(out, len as i64);
    Ok(())
}

#[cfg(feature = "lua")]
pub(crate) fn lua_collection_read(
    engine: &impl Engine,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    collections::read::<true>(&Native::new(&Adapter(engine)), name, args, out, version)
}

#[cfg(feature = "lua")]
pub(crate) fn lua_list_pop(
    engine: &impl Engine,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    collections::list_pop::<true>(
        &Native::new(&Adapter(engine)),
        engine,
        name,
        args,
        out,
        version,
    )
}

#[cfg(feature = "lua")]
pub(crate) fn lua_list_edit(
    engine: &impl Engine,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    // Legacy list layouts can scan or copy the full list. Check its size
    // inside the same staged scope before entering the ordinary edit.
    const MAX_LIST_EDIT_ITEMS: usize = 16_384;
    let adapter = Adapter(engine);
    let db = Native::new(&adapter);
    match db.llen(args.at(1)) {
        Ok(len) if len > MAX_LIST_EDIT_ITEMS => {
            return Err(invalid("ERR script list edit exceeds work budget"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            // Preserve normal argument/type error ordering in the parser.
        }
        Err(error) => return Err(error),
    }
    collections::run(&db, engine, name, args, out, version).map(|_| ())
}

pub(crate) use catalog::acl_metadata;
pub(super) use catalog::{key_arguments, replica_write, validate_family};

pub(crate) mod geo;
pub(crate) mod groups;
mod help;
mod hfield;
pub(crate) use help::{run as builtin_help, validate as validate_builtin_help};
mod hll;
mod iterate;
#[cfg(feature = "json")]
mod json;
#[cfg(feature = "json")]
mod json_edit;
#[cfg(feature = "json")]
mod json_get;
pub(crate) mod metadata;
pub(crate) mod migrate;
#[cfg(any(feature = "timeseries", feature = "probabilistic"))]
mod module_number;
mod multi_sorted;
#[cfg(feature = "probabilistic")]
mod probabilistic;
pub(super) mod scan;
mod sets;
mod smember;
mod sort;
mod sorted;
#[cfg(feature = "lua")]
pub(crate) use sorted::lua_read as lua_sorted_read;
mod sorted_transfer;
mod strings;
#[cfg(feature = "search")]
mod suggest;
#[cfg(feature = "timeseries")]
pub(crate) mod timeseries;
#[cfg(feature = "vector")]
mod vector;

pub(super) struct Adapter<'a, E>(pub(super) &'a E);

// Keep command-specific closures and their return values out of the storage
// engine's generic transaction, search and WAL paths. Only the editor crosses
// this boundary, borrowed on the stack for one synchronous call. A successful
// engine operation has to produce R by running its FnOnce exactly once.
type Entry<'a> = Option<EntryRef<'a, [u8]>>;
type BatchReader<'a> = dyn FnMut(&[Option<&[u8]>]) + 'a;
type ByteEditor<'a> = dyn FnMut(Entry<'_>) -> io::Result<(nazo_state::ByteEdit, ())> + 'a;
type ChangeEditor<'a> = dyn FnMut(Entry<'_>) -> (Change<Vec<u8>>, ()) + 'a;
type TransactionEditor<'a> =
    dyn FnMut(&[Entry<'_>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, ())> + 'a;

fn change_result<R>(
    edit: impl FnOnce(Entry<'_>) -> (Change<Vec<u8>>, R),
    apply: impl FnOnce(&mut ChangeEditor<'_>) -> io::Result<()>,
) -> io::Result<R> {
    let mut edit = Some(edit);
    let mut result = None;
    apply(&mut |entry| {
        let (change, value) = edit.take().unwrap()(entry);
        result = Some(value);
        (change, ())
    })?;
    Ok(result.unwrap())
}

fn transaction_result<R>(
    edit: impl FnOnce(&[Entry<'_>]) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    apply: impl FnOnce(&mut TransactionEditor<'_>) -> io::Result<()>,
) -> io::Result<R> {
    let mut edit = Some(edit);
    let mut result = None;
    apply(&mut |entries| {
        let (changes, value) = edit.take().unwrap()(entries)?;
        result = Some(value);
        Ok((changes, ()))
    })?;
    Ok(result.unwrap())
}

impl<E: Engine> NativeBackend for Adapter<'_, E> {
    fn native_set_store(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        self.0.set_backend()
    }
    fn native_memory(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        self.0.memory_view()
    }
    fn native_bitmap_roaring(&self) -> bool {
        self.0.bitmap_roaring() && !crate::replay::replaying()
    }
    fn native_opaque_search_catalog(&self) -> bool {
        self.0.opaque_search_catalog()
    }
    fn native_array_config(&self) -> nazo_state::native::ArrayConfig {
        self.0.array_config()
    }
    fn native_stream_config(&self) -> nazo_state::native::StreamConfig {
        self.0.stream_config()
    }
    fn native_indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        transaction_result(run, |edit| self.0.indexed_rename(keys, edit))
    }
    fn native_indexed_transaction<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        transaction_result(run, |edit| self.0.indexed_commit(keys, edit))
    }
    fn native_indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        change_result(edit, |apply| self.0.indexed_update(key, intent, apply))
    }
    fn native_lazy_expiry_enabled(&self) -> bool {
        self.0.lazy_expiry_enabled() && !crate::replay::replaying()
    }
    fn native_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.0.entry(key, read)
    }
    fn native_expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        self.0.commit_commands(&[key], |entries| {
            let accepted = accept(entries[0])? && entries[0].is_some();
            let change = if accepted {
                nazo_state::TransactionEdit::Expiration(at)
            } else {
                Change::Keep.into()
            };
            Ok((vec![change], accepted))
        })
    }
    fn native_time_instant(&self) -> Instant {
        self.0.command_time()
    }
    fn native_time_millis(&self) -> u64 {
        crate::engine::clock()
            .sample_at(self.0.command_time())
            .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64)
    }
    fn native_transaction<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        transaction_result(edit, |apply| self.0.commit_commands(keys, apply))
    }
    fn native_transaction_lookup<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.0.commit_lookup(keys, edit)
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let mut read = Some(read);
        let mut result = None;
        let visit: &mut BatchReader<'_> = &mut |rows| {
            result = Some(read.take().unwrap()(rows));
        };
        self.0.read_many_dyn(keys, visit)?;
        Ok(result.unwrap())
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.0.replace_many(pairs)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.0.ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.0
            .expire_if(key, at, |old| at.is_some() || old.is_some())
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.get(key, f)
    }
    fn native_indexed_byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        // Engine::byte_edit owns service admission, including staged rows.
        // The native default wrapper would query the Adapter's catalog from
        // inside prepare, while Staged already holds its mutable row borrow.
        self.native_byte_edit(key, intent, prepare)
    }
    fn native_byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        let mut prepare = Some(prepare);
        let mut result = None;
        let edit: &mut ByteEditor<'_> = &mut |entry| {
            let (change, value) = prepare.take().unwrap()(entry)?;
            result = Some(value);
            Ok((change, ()))
        };
        self.0.byte_edit(key, intent, edit)?;
        Ok(result.unwrap())
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        change_result(f, |edit| self.0.update(key, edit))
    }
}

fn invalid(text: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text)
}
pub(crate) fn integer<T: TryFrom<i64>>(v: &[u8]) -> io::Result<T> {
    use nazo_state::Codec;
    nazo_state::DecimalI64::decode(v)
        .ok()
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| invalid("ERR value is not an integer or out of range"))
}
fn score(v: &[u8]) -> io::Result<f64> {
    nazo_state::native::parse_float(v)
}
use crate::resp::aggregate_header as count;
fn float(out: &mut Vec<u8>, v: f64, ver: RespVersion) {
    let text = nazo_state::native::format_float(v);
    if ver == RespVersion::Resp3 {
        out.push(b',');
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        bulk(out, Some(text.as_bytes()));
    }
}
fn item(out: &mut Vec<u8>, value: Option<&[u8]>, ver: RespVersion) {
    if let Some(b) = value {
        bulk(out, Some(b));
    } else {
        out.extend_from_slice(resp::nil(ver));
    }
}

// The count is known after visiting the native range inside one read guard.
struct Aggregate<'a, const LUA: bool = false> {
    out: &'a mut Vec<u8>,
    start: usize,
    items: usize,
}
impl<'a> Aggregate<'a> {
    fn new(out: &'a mut Vec<u8>, marker: u8) -> Self {
        Self::start(out, marker)
    }
}

impl<'a, const LUA: bool> Aggregate<'a, LUA> {
    fn start(out: &'a mut Vec<u8>, marker: u8) -> Self {
        let start = out.len();
        count(out, marker, 0);
        Self {
            out,
            start,
            items: 1,
        }
    }
    fn room(&self, n: usize) -> io::Result<()> {
        let max = if LUA {
            crate::script_budget::SCRIPT_FRAME_BYTES
        } else {
            resp::MAX_FRAME
        };
        if n > max.saturating_sub(self.out.len() - self.start) {
            Err(invalid(if LUA {
                "ERR script command reply exceeds budget"
            } else {
                "ERR array reply exceeds service limit"
            }))
        } else {
            Ok(())
        }
    }
    fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if LUA && bytes.len() > crate::script_budget::SCRIPT_VALUE_BYTES {
            return Err(invalid("ERR script command reply exceeds budget"));
        }
        if bytes.len() > resp::MAX_BULK {
            return Err(invalid("ERR value exceeds service limit"));
        }
        self.item_room()?;
        self.room(bytes.len() + resp::decimal_digits(bytes.len()) + 5)?;
        resp::bulk(self.out, Some(bytes));
        Ok(())
    }
    fn item_room(&mut self) -> io::Result<()> {
        if LUA {
            if self.items >= crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            self.items += 1;
        }
        Ok(())
    }
    fn missing(&mut self, version: RespVersion) -> io::Result<()> {
        let nil = resp::nil(version);
        self.item_room()?;
        self.room(nil.len())?;
        self.out.extend_from_slice(nil);
        Ok(())
    }
    fn header(&mut self, n: usize) -> io::Result<()> {
        if n < 10 {
            self.room(4)?;
            self.out
                .extend_from_slice(&[b'*', b'0' + n as u8, b'\r', b'\n']);
            return Ok(());
        }
        let mut buf = [0; 24];
        let line = resp::numeric_line(&mut buf, b'*', n as i64);
        self.room(line.len())?;
        self.out.extend_from_slice(line);
        Ok(())
    }
    #[cfg(feature = "search")]
    fn score(&mut self, x: f64, ver: RespVersion) -> io::Result<()> {
        let rendered = nazo_state::native::format_float(x);
        let s = rendered.as_bytes();
        if ver == RespVersion::Resp2 {
            return self.bytes(s);
        }
        self.room(3 + s.len())?;
        self.out.push(b',');
        self.out.extend_from_slice(s);
        self.out.extend_from_slice(b"\r\n");
        Ok(())
    }
    fn stream_entry(
        &mut self,
        id: &[u8],
        fields: nazo_state::native::StreamFieldsRef<'_>,
    ) -> io::Result<()> {
        self.header(2)?;
        self.stream_body(id, fields)
    }
    fn stream_body(
        &mut self,
        id: &[u8],
        fields: nazo_state::native::StreamFieldsRef<'_>,
    ) -> io::Result<()> {
        self.bytes(id)?;
        self.header(fields.len() * 2)?;
        for field in fields {
            let (name, value) = field?;
            self.bytes(name)?;
            self.bytes(value)?;
        }
        Ok(())
    }
    fn finish(mut self, n: usize) -> io::Result<()> {
        let start = self.start;
        self.finish_at(start, n)
    }
    fn finish_at(&mut self, start: usize, n: usize) -> io::Result<()> {
        if n < 10 {
            self.out[start + 1] = b'0' + n as u8;
            return Ok(());
        }
        let mut buf = [0; 24];
        let header = resp::numeric_line(&mut buf, self.out[start], n as i64);
        self.room(header.len() - 4)?;
        self.out.splice(start..start + 4, header.iter().copied());
        Ok(())
    }
}

// The engine supplies the already ASCII-folded command word. Keep the original
// arguments for command-specific parsing and protocol error text.
pub(crate) fn execute(
    db: &impl Engine,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    execute_dyn(&crate::engine::DynEngineRef(db), name, args, out, ver)
}

#[cold]
#[inline(never)]
fn execute_dyn(
    db: &crate::engine::DynEngineRef<'_>,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    if builtin_help(args, out) {
        return Ok(true);
    }
    let start = out.len();
    let result = dispatch(db, name, args, out, ver);
    if out.len() - start > resp::MAX_FRAME {
        out.truncate(start);
        error(out, "-ERR reply exceeds service limit");
    }
    match result {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.truncate(start);
            native_error(out, &e);
            Ok(true)
        }
        other => other,
    }
}

pub(crate) fn native_error(out: &mut Vec<u8>, e: &io::Error) {
    let msg = e.to_string();
    if msg.starts_with("WRONGTYPE ") {
        out.push(b'-');
        error(out, &msg);
    } else {
        out.extend_from_slice(
            if ["ERR ", "NOGROUP ", "BUSYGROUP ", "TSDB: ", "INVALIDOBJ "]
                .iter()
                .any(|prefix| msg.starts_with(prefix))
            {
                b"-"
            } else {
                b"-ERR "
            },
        );
        error(out, &msg);
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct StreamLimits {
    max_count: usize,
    max_size: usize,
}
impl StreamLimits {
    fn set(&mut self, token: &[u8], raw: &[u8]) -> io::Result<bool> {
        let (slot, error) = if token.eq_ignore_ascii_case(b"MAXCOUNT") {
            (
                &mut self.max_count,
                "ERR MAXCOUNT must be a positive integer",
            )
        } else if token.eq_ignore_ascii_case(b"MAXSIZE") {
            (&mut self.max_size, "ERR MAXSIZE must be a positive integer")
        } else {
            return Ok(false);
        };
        let n = integer::<i64>(raw)?;
        if n <= 0 {
            return Err(invalid(error));
        }
        *slot = usize::try_from(n).unwrap_or(usize::MAX);
        Ok(true)
    }
    fn validate(self, count: usize) -> io::Result<()> {
        if self.max_count != 0 && count > self.max_count {
            return Err(invalid(
                "ERR MAXCOUNT must be greater than or equal to COUNT",
            ));
        }
        Ok(())
    }
    // An unfinished aggregate's placeholder is absent from Redis's running
    // byte counter. Completed subarrays include their final length headers.
    fn exhausted(self, reply: &Aggregate<'_>, emitted: usize, pending_headers: usize) -> bool {
        emitted > 0
            && (self.max_count != 0 && emitted >= self.max_count
                || self.max_size != 0
                    && reply.out.len() - reply.start - 4 * pending_headers >= self.max_size)
    }
}
pub(super) struct PlainRead<'a> {
    pub keys: Vec<&'a [u8]>,
    pub ids: Vec<&'a [u8]>,
    pub count: Option<usize>,
    pub block: Option<u64>,
    pub limits: StreamLimits,
}
impl<'a> PlainRead<'a> {
    pub fn parse(a: Args<'a>) -> io::Result<Self> {
        check_stream_arity(a)?;
        let mut i = 1;
        let mut count = None;
        let mut block = None;
        let mut limits = StreamLimits::default();
        let syntax = || invalid("ERR syntax error");
        while let Some(token) = a.get(i) {
            if token.eq_ignore_ascii_case(b"STREAMS") {
                break;
            }
            let raw = a.get(i + 1).ok_or_else(syntax)?;
            if token.eq_ignore_ascii_case(b"COUNT") {
                count = Some(integer::<i64>(raw)?.max(0) as usize);
            } else if token.eq_ignore_ascii_case(b"BLOCK") {
                block = Some(integer(raw)?);
            } else if !limits.set(token, raw)? {
                return Err(syntax());
            }
            i += 2;
        }
        if a.len() < i + 3 || !(a.len() - i - 1).is_multiple_of(2) {
            return Err(syntax());
        }
        let streams = (a.len() - i - 1) / 2;
        limits.validate(count.unwrap_or(0))?;
        Ok(Self {
            limits,
            keys: a.tail(i + 1).take(streams).collect(),
            ids: a.tail(i + 1 + streams).collect(),
            count,
            block,
        })
    }
}

pub(crate) fn check_stream_arity(a: Args<'_>) -> io::Result<()> {
    let mut name = [0u8; 16];
    let Some(name) = name.get_mut(..a.at(0).len()) else {
        return Ok(());
    };
    name.copy_from_slice(a.at(0));
    name.make_ascii_uppercase();
    let (label, arity): (&[u8], i64) = match &*name {
        b"XACK" => (b"xack", -4),
        b"XREAD" => (b"xread", -4),
        b"XREADGROUP" => (b"xreadgroup", -7),
        b"XSETID" => (b"xsetid", -3),
        b"XDELEX" => (b"xdelex", -5),
        b"XADD" => (b"xadd", -5),
        b"XAUTOCLAIM" => (b"xautoclaim", -6),
        b"XNACK" => (b"xnack", -7),
        b"XIDMPRECORD" => (b"xidmprecord", 5),
        b"XLEN" => (b"xlen", 2),
        b"XREVRANGE" => (b"xrevrange", -4),
        b"XCFGSET" => (b"xcfgset", -2),
        b"XDEL" => (b"xdel", -3),
        b"XPENDING" => (b"xpending", -3),
        b"XTRIM" => (b"xtrim", -4),
        b"XACKDEL" => (b"xackdel", -6),
        b"XCLAIM" => (b"xclaim", -6),
        b"XRANGE" => (b"xrange", -4),
        b"XGROUP" | b"XINFO" => {
            let mut sub = [0u8; 20];
            let raw = a.get(1).unwrap_or_default();
            let Some(sub) = sub.get_mut(..raw.len()) else {
                return Ok(());
            };
            sub.copy_from_slice(raw);
            sub.make_ascii_uppercase();
            match (&*name, &*sub) {
                (b"XGROUP", b"CREATE") => (b"xgroup|create", -5),
                (b"XGROUP", b"SETID") => (b"xgroup|setid", -5),
                (b"XGROUP", b"DESTROY") => (b"xgroup|destroy", 4),
                (b"XGROUP", b"CREATECONSUMER") => (b"xgroup|createconsumer", 5),
                (b"XGROUP", b"DELCONSUMER") => (b"xgroup|delconsumer", 5),
                (b"XGROUP", b"HELP") => (b"xgroup|help", 2),
                (b"XINFO", b"STREAM") => (b"xinfo|stream", -3),
                (b"XINFO", b"GROUPS") => (b"xinfo|groups", 3),
                (b"XINFO", b"CONSUMERS") => (b"xinfo|consumers", 4),
                (b"XINFO", b"HELP") => (b"xinfo|help", 2),
                (b"XGROUP", _) => (b"xgroup", -2),
                _ => (b"xinfo", -2),
            }
        }
        _ => return Ok(()),
    };
    if arity > 0 && a.len() != arity as usize || arity < 0 && a.len() < (-arity) as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "ERR wrong number of arguments for '{}' command",
                String::from_utf8_lossy(label)
            ),
        ));
    }
    Ok(())
}

pub(super) fn render_xread<B: NativeBackend>(
    db: &Native<B>,
    keys: &[&[u8]],
    ids: &[&[u8]],
    count: Option<usize>,
    limits: StreamLimits,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    let resp3 = v == RespVersion::Resp3;
    let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
    let mut streams = 0;
    let mut emitted = 0;
    db.visit_xread(keys, ids, count, |key, records| {
        if limits.exhausted(&reply, emitted, 1) {
            return Ok(());
        }
        streams += 1;
        if !resp3 {
            reply.header(2)?;
        }
        reply.bytes(key)?;
        let at = reply.out.len();
        reply.header(0)?;
        let mut entries = 0;
        for record in records {
            if limits.exhausted(&reply, emitted, 2) {
                break;
            }
            let (id, fields) = record?;
            emitted += 1;
            reply.stream_entry(&id, fields)?;
            entries += 1;
        }
        reply.finish_at(at, entries)
    })?;
    if streams == 0 {
        reply.out.truncate(reply.start);
        reply
            .out
            .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
    } else {
        reply.finish(streams)?;
    }
    Ok(streams != 0)
}

fn dispatch<E: Engine>(
    db: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    if name.starts_with(b"X") {
        check_stream_arity(a)?;
    }
    let adapter = Adapter(db);
    let db = Native::new(&adapter);
    let n = a.len();
    let key = || a.at(1);
    let tail = || a.tail(2).collect::<Vec<_>>();
    let resp3 = v == RespVersion::Resp3;
    // Route each owned verb once. A command in the native match below must not
    // visit unrelated module handlers before reaching its operation. Keep the
    // count form of LPOP/RPOP separate from their scalar forms, and retain the
    // family-prefix fallbacks after the exact verbs for unknown family members.
    match name {
        b"SRANDMEMBER" | b"SPOP" | b"HRANDFIELD" | b"ZRANDMEMBER" | b"HSCAN" | b"SSCAN"
        | b"ZSCAN" => return iterate::run(&db, name, a, out, v),
        b"INCRBYFLOAT" | b"INCREX" | b"SUBSTR" | b"LCS" | b"FLUSHALL" | b"FLUSHDB" | b"SWAPDB" => {
            return strings::run(adapter.0, name, a, out, v);
        }
        b"SORT" | b"SORT_RO" => return sort::run(adapter.0, name, a, out, v),
        b"ARGET" | b"ARSEEK" | b"ARLEN" | b"ARCOUNT" | b"ARNEXT" | b"ARGETRANGE" | b"ARMGET"
        | b"ARDEL" | b"ARINSERT" | b"ARLASTITEMS" | b"ARSET" | b"ARMSET" | b"ARDELRANGE"
        | b"ARSCAN" | b"ARRING" | b"AROP" | b"ARGREP" | b"ARINFO" => {
            return array::run(&db, name, a, out, v);
        }
        b"HEXPIRE" | b"HPEXPIRE" | b"HEXPIREAT" | b"HPEXPIREAT" | b"HSETEX" | b"HTTL"
        | b"HPTTL" | b"HEXPIRETIME" | b"HPEXPIRETIME" | b"HPERSIST" | b"HGETEX" | b"HGETDEL" => {
            return hfield::run(&db, name, a, out, v);
        }
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" | b"STTL" | b"SPTTL"
        | b"SEXPIRETIME" | b"SPEXPIRETIME" | b"SPERSIST" | b"SADDEX" => {
            return smember::run(&db, name, a, out);
        }
        b"BITCONVERT" | b"BITRANGEINTARRAY" | b"BITFIELD" | b"BITFIELD_RO" | b"BITCOUNT"
        | b"BITPOS" | b"BITOP" | b"BITROAROP" => {
            return bitmap::run(&db, adapter.0, name, a, out, v);
        }
        b"GEOADD"
        | b"GEOPOS"
        | b"GEOHASH"
        | b"GEODIST"
        | b"GEOSEARCH"
        | b"GEOSEARCHSTORE"
        | b"GEORADIUS"
        | b"GEORADIUS_RO"
        | b"GEORADIUSBYMEMBER"
        | b"GEORADIUSBYMEMBER_RO" => {
            let handled = geo::run(adapter.0, name, a, out, v)?;
            if handled
                && name == b"GEOADD"
                && let Some(key) = a.get(1)
            {
                adapter.0.list_pushed(key);
            }
            return Ok(handled);
        }
        b"PFSELFTEST" | b"PFDEBUG" | b"PFADD" | b"PFCOUNT" | b"PFMERGE" => {
            return hll::run(adapter.0, name, a, out);
        }
        b"ZADD" | b"ZINCRBY" | b"ZMSCORE" | b"ZRANK" | b"ZREVRANK" | b"ZPOPMIN" | b"ZPOPMAX"
        | b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX"
        | b"ZREMRANGEBYRANK" | b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE"
        | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX" | b"ZREVRANGEBYLEX" => {
            let handled = sorted::run(&db, name, a, out, v)?;
            if handled
                && matches!(name, b"ZADD" | b"ZINCRBY")
                && let Some(key) = a.get(1)
            {
                adapter.0.list_pushed(key);
            }
            return Ok(handled);
        }
        b"ZUNION" | b"ZINTER" | b"ZDIFF" | b"ZUNIONSTORE" | b"ZINTERSTORE" | b"ZDIFFSTORE"
        | b"ZINTERCARD" => return multi_sorted::run(adapter.0, name, a, out, v),
        b"ZRANGESTORE" | b"ZMOVE" | b"ZMPOP" | b"ZMOVEMEMBER" => {
            return sorted_transfer::run(adapter.0, name, a, out, v);
        }
        b"SMISMEMBER" | b"SMOVE" | b"SUNION" | b"SINTER" | b"SDIFF" | b"SUNIONSTORE"
        | b"SINTERSTORE" | b"SDIFFSTORE" | b"SINTERCARD" | b"SUNIONCARD" | b"SDIFFCARD" => {
            return sets::run(adapter.0, name, a, out, v);
        }
        b"HMGET" | b"HKEYS" | b"HVALS" | b"HSTRLEN" | b"HSETNX" | b"HINCRBY" | b"HINCRBYFLOAT"
        | b"LPUSHX" | b"RPUSHX" | b"LSET" | b"LTRIM" | b"LREM" | b"LINSERT" | b"LPOS" => {
            return collections::run(&db, adapter.0, name, a, out, v);
        }
        b"LPOP" | b"RPOP" if n == 3 => {
            return collections::run(&db, adapter.0, name, a, out, v);
        }
        b"BLESS" => bless::run(adapter.0, a, out)?,
        b"MIGRATE" => migrate::run(adapter.0, a, out)?,
        b"TRIMSLOTS" => migrate::trim(adapter.0, a, out)?,
        b"COMMAND" => catalog::run(a, out, v),
        #[cfg(feature = "json")]
        b"JSON.MSET" => return json::mset(adapter.0, a, out, v),
        b"KEYS" if n == 2 => scan::all_keys(adapter.0, key(), out)?,
        b"RANDOMKEY" if n == 1 => {
            use std::hash::BuildHasher;
            let random = std::hash::RandomState::new();
            let mut chosen = None::<(u64, Vec<u8>)>;
            adapter.0.visit_live_rows(&mut |key, _| {
                let rank = random.hash_one(key);
                if chosen.as_ref().is_none_or(|(best, _)| rank < *best) {
                    chosen = Some((rank, key.to_vec()));
                }
                Ok(())
            })?;
            item(out, chosen.as_ref().map(|(_, key)| key.as_slice()), v);
        }
        b"KEYS" | b"RANDOMKEY" => resp::wrong_arity(out, name),
        b"APPEND" if n == 3 => int(
            out,
            db.write_range_bounded(key(), None, a.at(2), resp::MAX_BULK)? as i64,
        ),
        b"SETRANGE" if n == 4 => {
            let offset = write_range_offset(a.at(2))?;
            int(
                out,
                db.write_range_bounded(key(), Some(offset), a.at(3), resp::MAX_BULK)? as i64,
            )
        }
        b"GETRANGE" if n == 4 => {
            db.read_range(key(), integer(a.at(2))?, integer(a.at(3))?, |value| {
                item(out, Some(value), v)
            })?
        }
        b"SETNX" if n == 3 => int(out, i64::from(db.set_nx(key(), a.at(2))?)),
        b"XDEL" if n == 3 => int(out, db.xdel(key(), &[a.at(2)])? as i64),
        b"XDEL" if n > 3 => int(out, db.xdel(key(), &tail())? as i64),
        b"TYPE" if n == 2 => {
            let _peek = nazo_state::AccessNoTouch::enter();
            out.push(b'+');
            error(out, db.key_type(key())?);
        }
        b"HSET" | b"HMSET" if n >= 4 && n.is_multiple_of(2) => {
            let changed = if n == 4 {
                db.hset(key(), a.at(2), a.at(3))?
            } else {
                let fields: Vec<_> = (2..n).step_by(2).map(|i| (a.at(i), a.at(i + 1))).collect();
                let result = db.hset_multiple(key(), &fields);
                if std::mem::size_of_val(fields.as_slice()) >= crate::RETAIN_BUFFER {
                    crate::discard_pages(fields);
                }
                result?
            };
            if name == b"HMSET" {
                out.extend_from_slice(resp::OK)
            } else {
                int(out, changed as i64)
            }
        }
        b"HGET" if n == 3 => db.hread(key(), a.at(2), |value| item(out, value, v))?,
        b"HEXISTS" if n == 3 => int(out, i64::from(db.hexists(key(), a.at(2))?)),
        b"HDEL" if n >= 3 => int(out, db.hdel(key(), &tail())? as i64),
        b"HLEN" if n == 2 => int(out, db.hlen(key())? as i64),
        b"HGETALL" if n == 2 => collections::read::<false>(&db, name, a, out, v)?,
        b"LPUSH" if n >= 3 => {
            let len = db.lpush(key(), &tail())?;
            adapter.0.list_pushed(key());
            int(out, len as i64);
        }
        b"RPUSH" if n >= 3 => {
            let len = db.rpush(key(), &tail())?;
            adapter.0.list_pushed(key());
            int(out, len as i64);
        }
        b"LPOP" if n == 2 => item(out, db.lpop_bounded(key(), resp::MAX_BULK)?.as_deref(), v),
        b"RPOP" if n == 2 => item(out, db.rpop_bounded(key(), resp::MAX_BULK)?.as_deref(), v),
        b"LINDEX" if n == 3 => {
            let index = integer(a.at(2))?;
            let count = db.visit_lrange(key(), index, index, |val| {
                item(out, Some(val), v);
                Ok(())
            })?;
            if count == 0 {
                item(out, None, v);
            }
        }
        b"LLEN" if n == 2 => int(out, db.llen(key())? as i64),
        b"LRANGE" if n == 4 => collections::read::<false>(&db, name, a, out, v)?,
        b"SADD" if n >= 3 => int(out, db.sadd(key(), &tail())? as i64),
        b"SREM" if n >= 3 => int(out, db.srem(key(), &tail())? as i64),
        b"SCARD" if n == 2 => int(out, db.scard(key())? as i64),
        b"SISMEMBER" if n == 3 => int(out, i64::from(db.sismember(key(), a.at(2))?)),
        b"SMEMBERS" if n == 2 => collections::read::<false>(&db, name, a, out, v)?,
        b"ZSCORE" if n == 3 => match db.zscore(key(), a.at(2))? {
            Some(s) => float(out, s, v),
            None => item(out, None, v),
        },
        b"ZCARD" if n == 2 => int(out, db.zcard(key())? as i64),
        b"ZREM" if n >= 3 => int(out, db.zrem(key(), &tail())? as i64),
        b"XADD" | b"XTRIM" => {
            use nazo_state::native::{StreamDeletePolicy, StreamThreshold, StreamTrim};
            let adding = name == b"XADD";
            let mut at = 2;
            let mut target = None;
            let mut policy = None;
            let mut no_create = false;
            let mut producer = None;
            let mut approximate = false;
            let mut limit = None;
            while let Some(token) = a.get(at) {
                if token.eq_ignore_ascii_case(b"MAXLEN") || token.eq_ignore_ascii_case(b"MINID") {
                    if target.is_some() {
                        return Err(invalid(
                            "ERR syntax error, MAXLEN and MINID options at the same time are not compatible",
                        ));
                    }
                    at += 1;
                    approximate = a.get(at) == Some(b"~");
                    if approximate || a.get(at) == Some(b"=") {
                        at += 1;
                    }
                    let arg = a.get(at).ok_or_else(|| invalid("ERR syntax error"))?;
                    target = Some(if token.eq_ignore_ascii_case(b"MAXLEN") {
                        let max: i64 = integer(arg)?;
                        StreamThreshold::MaxLen(
                            usize::try_from(max)
                                .map_err(|_| invalid("ERR The MAXLEN argument must be >= 0."))?,
                        )
                    } else {
                        StreamThreshold::min_id(arg)?
                    });
                } else if policy.is_none() && token.eq_ignore_ascii_case(b"KEEPREF") {
                    policy = Some(StreamDeletePolicy::KeepReferences);
                } else if policy.is_none() && token.eq_ignore_ascii_case(b"ACKED") {
                    policy = Some(StreamDeletePolicy::Acked);
                } else if policy.is_none() && token.eq_ignore_ascii_case(b"DELREF") {
                    policy = Some(StreamDeletePolicy::DeleteReferences);
                } else if token.eq_ignore_ascii_case(b"NOMKSTREAM") && adding {
                    no_create = true;
                } else if token.eq_ignore_ascii_case(b"LIMIT") {
                    at += 1;
                    let n: i64 = integer(a.get(at).ok_or_else(|| invalid("ERR syntax error"))?)?;
                    limit = Some(
                        usize::try_from(n)
                            .map_err(|_| invalid("ERR The LIMIT argument must be >= 0."))?,
                    );
                } else if adding
                    && (token.eq_ignore_ascii_case(b"IDMP")
                        || token.eq_ignore_ascii_case(b"IDMPAUTO"))
                {
                    if producer.is_some() {
                        return Err(invalid(
                            "ERR syntax error, IDMP/IDMPAUTO specified multiple times",
                        ));
                    }
                    at += 1;
                    let pid = a.get(at).ok_or_else(|| invalid("ERR syntax error"))?;
                    let iid = if token.eq_ignore_ascii_case(b"IDMP") {
                        at += 1;
                        Some(a.get(at).ok_or_else(|| invalid("ERR syntax error"))?)
                    } else {
                        None
                    };
                    if pid.is_empty() {
                        return Err(invalid(if iid.is_some() {
                            "ERR syntax error, IDMP requires a non-empty producer ID"
                        } else {
                            "ERR syntax error, IDMPAUTO requires a non-empty producer ID"
                        }));
                    }
                    if iid == Some(b"".as_slice()) {
                        return Err(invalid(
                            "ERR syntax error, IDMP requires a non-empty idempotent ID",
                        ));
                    }
                    producer = Some(nazo_state::native::StreamProducer {
                        producer: pid,
                        id: iid,
                    });
                } else if adding {
                    break;
                } else {
                    return Err(invalid("ERR syntax error"));
                }
                at += 1;
            }
            if limit.is_some() && !approximate {
                return Err(invalid(
                    "ERR syntax error, LIMIT cannot be used without the special ~ option",
                ));
            }
            let target = target.map(|threshold| StreamTrim {
                threshold,
                approximate_limit: approximate.then(|| {
                    limit.unwrap_or_else(|| adapter.0.stream_config().approximate_trim_limit())
                }),
            });
            let policy = policy.unwrap_or(StreamDeletePolicy::KeepReferences);
            if adding {
                if n < at + 3 || (n - at).is_multiple_of(2) {
                    return Err(invalid("ERR wrong number of arguments for 'xadd' command"));
                }
                let fields: Vec<_> = (at + 1..n)
                    .step_by(2)
                    .map(|i| (a.at(i), a.at(i + 1)))
                    .collect();
                let result = db.xadd_options(
                    key(),
                    a.at(at),
                    &fields,
                    nazo_state::native::StreamAddOptions {
                        no_create,
                        trim: target,
                        policy,
                        producer,
                    },
                )?;
                item(out, result.as_deref(), v);
            } else {
                let target = target.ok_or_else(|| {
                    invalid("ERR syntax error, XTRIM must be called with a trimming strategy")
                })?;
                int(out, db.xtrim(key(), target, policy)? as i64);
            }
        }
        b"XCFGSET" if n >= 2 => {
            let mut duration = None;
            let mut size = None;
            let mut i = 2;
            while i < n {
                let arg = a.get(i + 1).ok_or_else(|| invalid("ERR syntax error"))?;
                if a.at(i).eq_ignore_ascii_case(b"IDMP-DURATION") {
                    if duration.is_some() {
                        return Err(invalid("ERR IDMP-DURATION specified multiple times"));
                    }
                    duration = Some(integer::<i64>(arg)?.max(0) as u64);
                } else if a.at(i).eq_ignore_ascii_case(b"IDMP-MAXSIZE") {
                    if size.is_some() {
                        return Err(invalid("ERR IDMP-MAXSIZE specified multiple times"));
                    }
                    size = Some(integer::<i64>(arg)?.max(0) as usize);
                } else {
                    return Err(invalid("ERR syntax error"));
                }
                i += 2;
            }
            db.xcfgset(key(), duration, size)?;
            out.extend_from_slice(resp::OK);
        }
        b"XIDMPRECORD" if n == 5 => {
            db.xidmprecord(key(), a.at(2), a.at(3), a.at(4))?;
            out.extend_from_slice(resp::OK);
        }
        b"XSETID" if n >= 3 => {
            let mut added = None;
            let mut deleted = None;
            let mut i = 3;
            while i < n {
                let arg = a.get(i + 1).ok_or_else(|| invalid("ERR syntax error"))?;
                if a.at(i).eq_ignore_ascii_case(b"ENTRIESADDED") {
                    let n: i64 = integer(arg)?;
                    added = Some(
                        u64::try_from(n)
                            .map_err(|_| invalid("ERR entries_added must be positive"))?,
                    );
                } else if a.at(i).eq_ignore_ascii_case(b"MAXDELETEDID") {
                    deleted = Some(arg);
                } else {
                    return Err(invalid("ERR syntax error"));
                }
                i += 2;
            }
            db.xsetid(key(), a.at(2), added, deleted)?;
            out.extend_from_slice(resp::OK);
        }
        b"XLEN" if n == 2 => int(out, db.xlen(key())? as i64),
        b"XRANGE" | b"XREVRANGE" => {
            let descending = name == b"XREVRANGE";
            if n < 4 {
                return Err(invalid(if descending {
                    "ERR wrong number of arguments for 'xrevrange' command"
                } else {
                    "ERR wrong number of arguments for 'xrange' command"
                }));
            }
            let (min, max) = if descending {
                (a.at(3), a.at(2))
            } else {
                (a.at(2), a.at(3))
            };
            let range = StreamRange::parse(min, max)?;
            let mut limit = None;
            let mut options = a.tail(4);
            while let Some(option) = options.next() {
                if !option.eq_ignore_ascii_case(b"COUNT") {
                    return Err(invalid("ERR syntax error"));
                }
                let raw = options.next().ok_or_else(|| invalid("ERR syntax error"))?;
                let count = integer::<i64>(raw)?.max(0);
                limit = Some(usize::try_from(count).unwrap_or(usize::MAX));
            }
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_stream_range(key(), range, limit, descending, |id, fields| {
                reply.stream_entry(id, fields)
            })?;
            if let Some(count) = count {
                reply.finish(count)?;
            } else {
                reply.out.truncate(reply.start);
                reply
                    .out
                    .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
            }
        }
        b"XREAD" => {
            let request = PlainRead::parse(a)?;
            render_xread(
                &db,
                &request.keys,
                &request.ids,
                request.count,
                request.limits,
                out,
                v,
            )?;
        }
        b"GETBIT" if n == 3 => {
            let offset = bitmap::offset(a.at(2), adapter.0.bitmap_max_bytes())?;
            int(out, i64::from(db.getbit(key(), offset)?));
        }
        b"SETBIT" if n == 4 => {
            setbit(&db, a, out, adapter.0.bitmap_max_bytes())?;
        }
        b"XREADGROUP" => groups::read(adapter.0, a, out, v)?,
        b"XGROUP" | b"XACK" | b"XNACK" | b"XACKDEL" | b"XDELEX" | b"XPENDING" | b"XCLAIM"
        | b"XAUTOCLAIM" | b"XINFO" => groups::execute(adapter.0, name, a, out, v)?,
        #[cfg(feature = "vector")]
        b"VADD" | b"VREM" | b"VCARD" | b"VDIM" | b"VSIM" | b"VISMEMBER" | b"VGETATTR"
        | b"VSETATTR" | b"VINFO" | b"VEMB" | b"VRANGE" | b"VRANDMEMBER" | b"VLINKS" => {
            vector::execute(&db, name, a, out, v)?
        }
        b"APPEND" | b"SETRANGE" | b"GETRANGE" | b"SETNX" | b"XDEL" | b"TYPE" | b"HSET"
        | b"HMSET" | b"HGET" | b"HEXISTS" | b"HDEL" | b"HLEN" | b"HGETALL" | b"LPUSH"
        | b"RPUSH" | b"LPOP" | b"RPOP" | b"LLEN" | b"LINDEX" | b"LRANGE" | b"SADD" | b"SREM"
        | b"SCARD" | b"SISMEMBER" | b"SMEMBERS" | b"ZSCORE" | b"ZCARD" | b"ZREM" | b"XLEN"
        | b"GETBIT" | b"SETBIT" => resp::wrong_arity(out, name),
        #[cfg(feature = "probabilistic")]
        name if [b"BF.".as_slice(), b"CF.", b"CMS.", b"TOPK.", b"TDIGEST."]
            .iter()
            .any(|prefix| name.starts_with(prefix)) =>
        {
            return probabilistic::execute(adapter.0, name, a, out, v);
        }
        #[cfg(feature = "search")]
        name if name.starts_with(b"FT.SUG") => return suggest::run(&db, name, a, out, v),
        #[cfg(feature = "timeseries")]
        name if name.starts_with(b"TS.") => {
            return timeseries::execute(adapter.0, name, a, out, v);
        }
        #[cfg(feature = "timeseries")]
        name if name.starts_with(b"TIMESERIES.") => {
            let Some(coordinator) = adapter.0.time_series_cluster() else {
                return Ok(false);
            };
            let blocked = if adapter.0.is_staged() {
                Some("-ERR Blocking module command called from transaction")
            } else {
                None
            };
            return Ok(coordinator.command(a, out, blocked));
        }
        #[cfg(feature = "json")]
        name if name.starts_with(b"JSON.") => return json::execute(&db, name, a, out, v),
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
#[path = "../tests/unit/commands.rs"]
mod tests;
