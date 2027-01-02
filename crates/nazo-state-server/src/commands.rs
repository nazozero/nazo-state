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

pub(crate) use catalog::{acl_metadata, key_range, visit_keys};
#[cfg(feature = "replication")]
pub(super) use catalog::{key_arguments, replica_write};
pub(super) use catalog::{validate_family, validate_known_family};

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
    #[cfg(feature = "disk")]
    const WIDE_PUTS: bool = E::DISK;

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
        crate::engine::epoch_millis(self.0.command_time()).map_or(0, |ms| ms as u64)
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
// A limit beyond addressable rows cannot narrow a result on this host.
pub(crate) fn count_limit(n: i64) -> usize {
    usize::try_from(n.max(0)).unwrap_or(usize::MAX)
}
fn parse_limit(v: &[u8]) -> io::Result<usize> {
    integer::<u64>(v).map(|n| usize::try_from(n).unwrap_or(usize::MAX))
}
fn score(v: &[u8]) -> io::Result<f64> {
    nazo_state::native::parse_float(v)
}
use crate::resp::aggregate_header as count;
fn emit_members<'a, T>(
    out: &mut Vec<u8>,
    rows: impl ExactSizeIterator<Item = (&'a [u8], T)>,
    extra: bool,
    ver: RespVersion,
    encode: impl Fn(&mut Vec<u8>, T),
) {
    let start = out.len();
    let nested = extra && ver == RespVersion::Resp3;
    count(out, b'*', rows.len() * if extra && !nested { 2 } else { 1 });
    for (key, value) in rows {
        if nested {
            count(out, b'*', 2);
        }
        bulk(out, Some(key));
        if extra {
            encode(out, value);
        }
        // finish_reply replaces this frame. Stop expanding repeated draws now.
        if out.len() - start > resp::MAX_FRAME {
            break;
        }
    }
}

fn float(out: &mut Vec<u8>, v: f64, ver: RespVersion) {
    let text = nazo_state::native::format_float(v);
    crate::resp::double(out, text.as_bytes(), ver == RespVersion::Resp3);
}
fn item(out: &mut Vec<u8>, value: Option<&[u8]>, ver: RespVersion) {
    if let Some(b) = value {
        bulk(out, Some(b));
    } else {
        out.extend_from_slice(resp::nil(ver));
    }
}

// The count is known after visiting the native range inside one read guard.
struct Aggregate<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
}
impl<'a> Aggregate<'a> {
    fn new(out: &'a mut Vec<u8>, marker: u8) -> Self {
        let start = out.len();
        count(out, marker, 0);
        Self { out, start }
    }
    fn room(&self, n: usize) -> io::Result<()> {
        if n > resp::MAX_FRAME.saturating_sub(self.out.len() - self.start) {
            Err(invalid("ERR array reply exceeds service limit"))
        } else {
            Ok(())
        }
    }
    fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() > resp::MAX_BULK {
            return Err(invalid("ERR value exceeds service limit"));
        }
        self.room(resp::bulk_size(bytes))?;
        resp::bulk(self.out, Some(bytes));
        Ok(())
    }
    fn header(&mut self, n: usize) -> io::Result<()> {
        self.checked_header(b'*', n)
    }
    fn map_header(&mut self, pairs: usize, version: RespVersion) -> io::Result<()> {
        let (marker, count) = resp::map_shape(pairs, version);
        self.checked_header(marker, count)
    }
    #[inline]
    fn checked_header(&mut self, marker: u8, count: usize) -> io::Result<()> {
        if count < 10 {
            self.room(4)?;
            self.out
                .extend_from_slice(&[marker, b'0' + count as u8, b'\r', b'\n']);
            return Ok(());
        }
        let mut buf = [0; 24];
        let line = resp::numeric_line(&mut buf, marker, count as i64);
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
        resp::double(self.out, s, true);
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

/// All array commands operate on the first key and support staged execution.
pub(crate) fn array_command(name: &[u8]) -> bool {
    matches!(
        name,
        b"ARGET"
            | b"ARSEEK"
            | b"ARLEN"
            | b"ARCOUNT"
            | b"ARNEXT"
            | b"ARGETRANGE"
            | b"ARMGET"
            | b"ARDEL"
            | b"ARINSERT"
            | b"ARLASTITEMS"
            | b"ARSET"
            | b"ARMSET"
            | b"ARDELRANGE"
            | b"ARSCAN"
            | b"ARRING"
            | b"AROP"
            | b"ARGREP"
            | b"ARINFO"
    )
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
    execute_dyn(&db.erased(), name, args, out, ver)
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
    let start = out.len();
    let result = dispatch(db, name, args, out, ver);
    finish_reply(out, start, result, true)
}

fn finish_reply<T>(
    out: &mut Vec<u8>,
    start: usize,
    result: io::Result<T>,
    handled: T,
) -> io::Result<T> {
    if out.len() - start > resp::MAX_FRAME {
        out.truncate(start);
        error(out, "-ERR reply exceeds service limit");
    }
    match result {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.truncate(start);
            native_error(out, &e);
            Ok(handled)
        }
        other => other,
    }
}

pub(crate) fn native_error(out: &mut Vec<u8>, e: &io::Error) {
    let msg = e.to_string();
    if [
        "WRONGTYPE ",
        "ERR ",
        "NOGROUP ",
        "BUSYGROUP ",
        "TSDB: ",
        "INVALIDOBJ ",
    ]
    .iter()
    .any(|prefix| msg.starts_with(prefix))
    {
        out.push(b'-');
    } else {
        out.extend_from_slice(b"-ERR ");
    }
    error(out, &msg);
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
        *slot = count_limit(n);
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
        let req = stream_request::<false>(a)?;
        Ok(Self {
            limits: req.limits,
            keys: req.streams.keys().collect(),
            ids: req.streams.ids().collect(),
            count: req.count,
            block: req.block,
        })
    }
}

/// The validated tail after STREAMS contains all keys followed by all IDs.
#[derive(Clone, Copy)]
pub(crate) struct StreamInputs<'a>(Args<'a>);

impl<'a> StreamInputs<'a> {
    pub(crate) fn keys(self) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        self.0.tail(0).take(self.0.len() / 2)
    }

    fn ids(self) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        self.0.tail(self.0.len() / 2)
    }
}

pub(crate) struct StreamRequest<'a> {
    pub(crate) streams: StreamInputs<'a>,
    count: Option<usize>,
    block: Option<u64>,
    limits: StreamLimits,
    group: Option<(&'a [u8], &'a [u8])>,
    no_ack: bool,
    claim: Option<u64>,
}

// GROUP consumes two arbitrary names, either of which may itself be STREAMS.
pub(crate) fn stream_request<const GROUP: bool>(args: Args<'_>) -> io::Result<StreamRequest<'_>> {
    let n = args.len();
    let is = |at, name: &[u8]| {
        args.get(at)
            .is_some_and(|arg| arg.eq_ignore_ascii_case(name))
    };
    let syntax = || invalid("ERR syntax error");
    let mut group = None;
    let mut claim = None;
    let mut i = 1;
    let mut count = None;
    let mut limits = StreamLimits::default();
    let mut no_ack = false;
    let mut block = None;
    while i < n && !is(i, b"STREAMS") {
        if GROUP && is(i, b"GROUP") {
            group = Some((
                args.get(i + 1).ok_or_else(syntax)?,
                args.get(i + 2).ok_or_else(syntax)?,
            ));
            i += 3;
        } else if GROUP && is(i, b"CLAIM") {
            let value: i64 = integer(args.get(i + 1).ok_or_else(syntax)?)
                .map_err(|_| invalid("ERR min-idle-time is not an integer or out of range"))?;
            claim = Some(
                value
                    .try_into()
                    .map_err(|_| invalid("ERR min-idle-time must be a positive integer"))?,
            );
            i += 2;
        } else if GROUP && is(i, b"NOACK") {
            no_ack = true;
            i += 1;
        } else if is(i, b"COUNT") {
            count = Some(count_limit(integer(args.get(i + 1).ok_or_else(syntax)?)?));
            i += 2;
        } else if is(i, b"BLOCK") {
            block = Some(integer::<u64>(args.get(i + 1).ok_or_else(syntax)?)?);
            i += 2;
        } else if limits.set(args.at(i), args.get(i + 1).ok_or_else(syntax)?)? {
            i += 2;
        } else {
            return Err(syntax());
        }
    }

    if GROUP {
        limits.validate(count.unwrap_or_default())?;
        if group.is_none() {
            return Err(invalid("ERR Missing GROUP option for XREADGROUP"));
        }
    }
    let tail = n.saturating_sub(i + 1);
    if tail < 2 || !tail.is_multiple_of(2) {
        return Err(syntax());
    }
    if !GROUP {
        limits.validate(count.unwrap_or_default())?;
    }
    Ok(StreamRequest {
        streams: StreamInputs(args.skip(i + 1)),
        count,
        limits,
        block,
        group,
        no_ack,
        claim,
    })
}

fn check_stream_arity(a: Args<'_>) -> io::Result<()> {
    if let Some((_, row)) = metadata::resolve(a)
        && !row.accepts_arity(a.len())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("ERR wrong number of arguments for '{}' command", row.lookup),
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
        reply.out.extend_from_slice(resp::nil_array(v));
    } else {
        reply.finish(streams)?;
    }
    Ok(streams != 0)
}

/// Flat native visits share argument parsing and traversal across reply formats.
#[derive(Clone, Copy)]
pub(crate) enum Sequence<'a> {
    Members(&'a [u8]),
    Fields(&'a [u8]),
    Range(&'a [u8], &'a [u8], &'a [u8]),
}
impl<'a> Sequence<'a> {
    pub(crate) fn parse(name: &[u8], a: Args<'a>) -> Option<Self> {
        match (name, a.len()) {
            (b"SMEMBERS", 2) => Some(Self::Members(a.at(1))),
            (b"HGETALL", 2) => Some(Self::Fields(a.at(1))),
            (b"LRANGE", 4) => Some(Self::Range(a.at(1), a.at(2), a.at(3))),
            _ => None,
        }
    }
    pub(crate) fn marker(self, ver: RespVersion) -> u8 {
        match (ver, self) {
            (RespVersion::Resp3, Self::Members(_)) => b'~',
            (RespVersion::Resp3, Self::Fields(_)) => b'%',
            _ => b'*',
        }
    }
    pub(crate) fn visit(
        self,
        engine: &impl Engine,
        ver: RespVersion,
        mut emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let adapter = Adapter(engine);
        let db = Native::new(&adapter);
        match self {
            Self::Members(key) => db.visit_smembers(key, emit),
            Self::Fields(key) => {
                let count = db.visit_hgetall(key, |field, value| {
                    emit(field)?;
                    emit(value)
                })?;
                Ok(if ver == RespVersion::Resp3 {
                    count
                } else {
                    2 * count
                })
            }
            Self::Range(key, start, stop) => {
                db.visit_lrange(key, integer(start)?, integer(stop)?, emit)
            }
        }
    }
}

fn dispatch<E: Engine>(
    db: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    if name.starts_with(b"X") && !matches!(name, b"XREAD" | b"XREADGROUP") {
        check_stream_arity(a)?;
    }
    let adapter = Adapter(db);
    let db = Native::new(&adapter);
    let n = a.len();
    let key = || a.at(1);
    let tail = || a.tail(2).collect::<smallvec::SmallVec<[_; 1]>>();
    // Route each owned verb once. A command in the native match below must not
    // visit unrelated module handlers before reaching its operation. Keep the
    // count form of LPOP/RPOP separate from their scalar forms, and retain the
    // family-prefix fallbacks after the exact verbs for unknown family members.
    match name {
        b"SRANDMEMBER" | b"SPOP" | b"HRANDFIELD" | b"ZRANDMEMBER" | b"HSCAN" | b"SSCAN"
        | b"ZSCAN" => return iterate::run(&db, name, a, out, v),
        b"INCRBYFLOAT" | b"INCREX" | b"LCS" | b"FLUSHALL" | b"FLUSHDB" | b"SWAPDB" => {
            return strings::run(adapter.0, name, a, out, v);
        }
        b"SORT" | b"SORT_RO" => return sort::run(adapter.0, name, a, out, v),
        _ if array_command(name) => {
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
        | b"GEORADIUSBYMEMBER_RO" => return geo::run(adapter.0, name, a, out, v),
        b"PFSELFTEST" | b"PFDEBUG" | b"PFADD" | b"PFCOUNT" | b"PFMERGE" => {
            return hll::run(adapter.0, name, a, out);
        }
        b"ZADD" | b"ZINCRBY" | b"ZMSCORE" | b"ZRANK" | b"ZREVRANK" | b"ZPOPMIN" | b"ZPOPMAX"
        | b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX"
        | b"ZREMRANGEBYRANK" | b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE"
        | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX" | b"ZREVRANGEBYLEX" => {
            return sorted::run(adapter.0, name, a, out, v);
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
            adapter.0.visit_live_keys(&mut |key| {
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
            let offset = usize::try_from(integer::<i64>(a.at(2))?)
                .map_err(|_| invalid("ERR offset is out of range"))?;
            int(
                out,
                db.write_range_bounded(key(), Some(offset), a.at(3), resp::MAX_BULK)? as i64,
            )
        }
        b"GETRANGE" | b"SUBSTR" if n == 4 => {
            db.read_range(key(), integer(a.at(2))?, integer(a.at(3))?, |value| {
                item(out, Some(value), v)
            })?
        }
        b"SETNX" if n == 3 => {
            #[cfg(feature = "disk")]
            if adapter
                .0
                .indexed_type(key())?
                .is_some_and(|(kind, _)| kind != "none")
            {
                int(out, 0);
                return Ok(true);
            }
            int(out, i64::from(db.set_nx(key(), a.at(2))?));
        }
        b"XDEL" if n == 3 => int(out, db.xdel(key(), &[a.at(2)])? as i64),
        b"XDEL" if n > 3 => int(out, db.xdel(key(), &tail())? as i64),
        b"TYPE" if n == 2 => {
            let _peek = nazo_state::AccessNoTouch::enter();
            out.push(b'+');
            #[cfg(feature = "disk")]
            if let Some((kind, _)) = adapter.0.indexed_type(key())? {
                error(out, kind);
                return Ok(true);
            }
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
        b"HGETALL" | b"LRANGE" | b"SMEMBERS" => {
            if let Some(sequence) = Sequence::parse(name, a) {
                let mut reply = Aggregate::new(out, sequence.marker(v));
                let count = sequence.visit(adapter.0, v, |val| reply.bytes(val))?;
                reply.finish(count)?;
            } else {
                resp::wrong_arity(out, name);
            }
        }
        b"HLEN" if n == 2 => int(out, db.hlen(key())? as i64),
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
        b"SADD" if n >= 3 => int(out, db.sadd(key(), &tail())? as i64),
        b"SREM" if n >= 3 => int(out, db.srem(key(), &tail())? as i64),
        b"SCARD" if n == 2 => int(out, db.scard(key())? as i64),
        b"SISMEMBER" if n == 3 => int(out, i64::from(db.sismember(key(), a.at(2))?)),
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
                        let max = integer(arg)?;
                        if max < 0 {
                            return Err(invalid("ERR The MAXLEN argument must be >= 0."));
                        }
                        StreamThreshold::MaxLen(count_limit(max))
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
                    let arg = a.get(at).ok_or_else(|| invalid("ERR syntax error"))?;
                    let n = integer(arg)?;
                    if n < 0 {
                        return Err(invalid("ERR The LIMIT argument must be >= 0."));
                    }
                    limit = Some(count_limit(n));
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
                let fields: smallvec::SmallVec<[(&[u8], &[u8]); 2]> = (at + 1..n)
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
                    size = Some(count_limit(integer(arg)?));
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
                limit = Some(count_limit(integer(raw)?));
            }
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_stream_range(key(), range, limit, descending, |id, fields| {
                reply.stream_entry(id, fields)
            })?;
            if let Some(count) = count {
                reply.finish(count)?;
            } else {
                reply.out.truncate(reply.start);
                reply.out.extend_from_slice(resp::nil_array(v));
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
            let offset = bitmap::offset(a.at(2), adapter.0.bitmap_max_bytes())?;
            let bit = match a.at(3) {
                b"0" => false,
                b"1" => true,
                _ => return Err(invalid("ERR bit is not an integer or out of range")),
            };
            int(
                out,
                i64::from(db.setbit_bounded(
                    key(),
                    offset,
                    bit,
                    if crate::replay::replaying() {
                        usize::MAX
                    } else {
                        adapter.0.bitmap_max_bytes()
                    },
                )?),
            );
        }
        b"XREADGROUP" => groups::read(adapter.0, a, out, v)?,
        b"XGROUP" | b"XACK" | b"XNACK" | b"XACKDEL" | b"XDELEX" | b"XPENDING" | b"XCLAIM"
        | b"XAUTOCLAIM" | b"XINFO" => groups::execute(adapter.0, name, a, out, v)?,
        #[cfg(feature = "vector")]
        b"VADD" | b"VREM" | b"VCARD" | b"VDIM" | b"VSIM" | b"VISMEMBER" | b"VGETATTR"
        | b"VSETATTR" | b"VINFO" | b"VEMB" | b"VRANGE" | b"VRANDMEMBER" | b"VLINKS" => {
            vector::execute(&db, name, a, out, v)?
        }
        b"APPEND" | b"SETRANGE" | b"GETRANGE" | b"SUBSTR" | b"SETNX" | b"XDEL" | b"TYPE"
        | b"HSET" | b"HMSET" | b"HGET" | b"HEXISTS" | b"HDEL" | b"HLEN" | b"LPUSH" | b"RPUSH"
        | b"LPOP" | b"RPOP" | b"LLEN" | b"LINDEX" | b"SADD" | b"SREM" | b"SCARD" | b"SISMEMBER"
        | b"ZSCORE" | b"ZCARD" | b"ZREM" | b"XLEN" | b"GETBIT" | b"SETBIT" => {
            resp::wrong_arity(out, name)
        }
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
        _ => return Ok(builtin_help(a, out)),
    }
    Ok(true)
}

#[cfg(test)]
#[path = "../tests/unit/commands.rs"]
mod tests;
