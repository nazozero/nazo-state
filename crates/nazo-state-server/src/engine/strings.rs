use super::{
    Args, Change, Codec, Duration, Engine, Instant, NIL, OK, UNIX_EPOCH, bulk, clock, conditional,
    decode_string, encode_string, error, int, io,
};

pub(crate) const WRONGTYPE: &str =
    "-WRONGTYPE Operation against a key holding the wrong kind of value";

pub(crate) fn string_value(raw: &[u8]) -> Result<&[u8], &'static str> {
    nazo_state::native::string_bytes(raw).ok_or(WRONGTYPE)
}

pub(crate) fn string_bulk(out: &mut Vec<u8>, value: Option<&[u8]>) -> bool {
    match value.map(string_value).transpose() {
        Ok(value) => bulk(out, value),
        Err(message) => {
            error(out, message);
            false
        }
    }
}

/// Reply before changing the deadline. An error reply, missing key or
/// PERSIST on a permanent value must not produce a write.
pub(crate) fn getex_change(
    out: &mut Vec<u8>,
    entry: Option<super::EntryRef<'_, [u8]>>,
    at: Option<Instant>,
) -> bool {
    string_bulk(out, entry.map(|row| row.value))
        && entry.is_some_and(|row| at.is_some() || row.expires_at.is_some())
}

pub(super) const SYNTAX: &str = "-ERR syntax error";

pub(super) const INTEGER: &str = "-ERR value is not an integer or out of range";
const TIME: &str = "-ERR invalid expire time";
type Syntax<T> = Result<T, &'static str>;

pub(super) fn is(word: &[u8], upper: &[u8]) -> bool {
    word.eq_ignore_ascii_case(upper)
}

pub(super) fn number(bytes: &[u8]) -> Syntax<i64> {
    nazo_state::DecimalI64::decode(bytes).map_err(|_| INTEGER)
}

pub(crate) fn deadline(
    now: Instant,
    unit: &[u8],
    value: &[u8],
    set: bool,
) -> Syntax<(Instant, bool)> {
    let value = number(value)?;
    if set && value <= 0 {
        return Err(TIME);
    }
    let epoch = is(unit, b"EXAT") || is(unit, b"PXAT");
    let seconds = is(unit, b"EX") || is(unit, b"EXAT");
    let millis = value
        .checked_mul(if seconds { 1000 } else { 1 })
        .ok_or(TIME)?;
    let anchor = clock();
    let (wall, now) = anchor.sample_at(now).ok_or(TIME)?;
    let wall_ms = wall
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TIME)?
        .as_millis();
    let wall_ms = i64::try_from(wall_ms).map_err(|_| TIME)?;
    let target = if epoch {
        millis
    } else {
        wall_ms.checked_add(millis).ok_or(TIME)?
    };
    if target <= wall_ms {
        return Ok((now, true));
    }
    let at = anchor
        .to_instant(
            UNIX_EPOCH
                .checked_add(Duration::from_millis(target as u64))
                .ok_or(TIME)?,
        )
        .ok_or(TIME)?;
    Ok((at, false))
}

#[derive(Default)]
pub(super) struct SetOptions<'a> {
    pub(super) condition: Option<(conditional::Comparison, &'a [u8])>,
    pub(super) nx: bool,
    pub(super) xx: bool,
    pub(super) get: bool,
    pub(super) keep: bool,
    pub(super) until: Option<Instant>,
    pub(super) due: bool,
}

impl<'a> SetOptions<'a> {
    pub(super) fn parse_tail<const SINGLE: bool>(
        &mut self,
        db: &impl Engine,
        mut tail: impl Iterator<Item = &'a [u8]>,
    ) -> Syntax<()> {
        let mut time: Option<(&[u8], &[u8])> = None;
        while let Some(arg) = tail.next() {
            if is(arg, b"NX") && !self.xx && self.condition.is_none() {
                self.nx = true
            } else if is(arg, b"XX") && !self.nx && self.condition.is_none() {
                self.xx = true
            } else if SINGLE && is(arg, b"GET") {
                self.get = true
            } else if is(arg, b"KEEPTTL") && time.is_none() {
                self.keep = true
            } else if matches_time(arg) && !self.keep && time.is_none_or(|(unit, _)| is(unit, arg))
            {
                time = Some((arg, tail.next().ok_or(SYNTAX)?));
            } else if SINGLE
                && let Some(cmp) = conditional::Comparison::parse(arg)
                && !self.nx
                && !self.xx
                && self.condition.is_none_or(|(old, _)| old == cmp)
            {
                self.condition = Some((cmp, tail.next().ok_or(SYNTAX)?));
            } else {
                return Err(SYNTAX);
            }
        }
        if let Some((unit, value)) = time {
            self.set_deadline(db.command_time(), unit, value)?
        }
        Ok(())
    }

    pub(super) fn set_deadline(&mut self, now: Instant, unit: &[u8], value: &[u8]) -> Syntax<()> {
        let (until, due) = deadline(now, unit, value, true)?;
        self.until = Some(until);
        self.due = due;
        Ok(())
    }

    // A staged collection can exist without a string image. Its caller checks
    // the type before a GET or comparison could consume the old bytes.
    fn change<V>(
        &self,
        out: &mut Vec<u8>,
        value: impl FnOnce() -> V,
        exists: bool,
        old: Option<&[u8]>,
        deadline: Option<Instant>,
    ) -> Change<V> {
        let mut accepted = !(self.nx && exists || self.xx && !exists);
        if let Some((cmp, wanted)) = self.condition {
            match cmp.accepts(old, wanted) {
                Ok(pass) => accepted &= pass,
                Err(reason) => {
                    error(out, reason);
                    return Change::Keep;
                }
            }
        }
        if self.get {
            if !string_bulk(out, old) {
                return Change::Keep;
            }
        } else {
            out.extend_from_slice(if accepted { OK } else { NIL });
        }
        if !accepted {
            Change::Keep
        } else if self.due {
            Change::Delete
        } else {
            Change::Put {
                value: value(),
                expires_at: if self.keep { deadline } else { self.until },
            }
        }
    }
}

pub(super) fn set_options<'a>(db: &impl Engine, args: Args<'a>) -> Syntax<SetOptions<'a>> {
    let mut opt = SetOptions::default();
    if args.len() == 4 {
        let arg = args.at(3);
        if is(arg, b"NX") {
            opt.nx = true;
            return Ok(opt);
        }
        if is(arg, b"XX") {
            opt.xx = true;
            return Ok(opt);
        }
        if is(arg, b"GET") {
            opt.get = true;
            return Ok(opt);
        }
        if is(arg, b"KEEPTTL") {
            opt.keep = true;
            return Ok(opt);
        }
        return Err(SYNTAX);
    }
    opt.parse_tail::<true>(db, args.tail(3))?;
    Ok(opt)
}

pub(super) fn matches_time(arg: &[u8]) -> bool {
    [b"EX".as_slice(), b"PX", b"EXAT", b"PXAT"]
        .iter()
        .any(|mode| is(arg, mode))
}

pub(super) fn store<E: Engine>(
    db: &E,
    out: &mut Vec<u8>,
    key: &[u8],
    value: &[u8],
    opt: SetOptions<'_>,
) -> io::Result<()> {
    let encoded = encode_string(value);
    let value = encoded.as_ref();
    if opt.condition.is_none() && !opt.nx && !opt.xx && !opt.get && !opt.keep {
        if opt.due {
            db.delete(key)?;
        } else {
            db.put(key, value, opt.until)?;
        }
        out.extend_from_slice(OK);
        return Ok(());
    }
    #[cfg(feature = "disk")]
    if E::DISK && !opt.get && opt.condition.is_none() {
        return db.command_scope(|read| {
            let old = read.expiration(key)?;
            let change = opt.change(out, || value.to_vec(), old.is_some(), None, old.flatten());
            let edits = match change {
                Change::Keep => Vec::new(),
                _ => vec![(key.to_vec(), change.into())],
            };
            Ok((edits, ()))
        });
    }
    if db.is_staged()
        && let Some((count, deadline)) = db.set_backend().and_then(|s| s.staged_set(key))
    {
        let exists = count != 0;
        if exists && (opt.get || opt.condition.is_some()) {
            error(out, WRONGTYPE);
            return Ok(());
        }
        match opt.change(out, || value, exists, None, deadline) {
            Change::Keep => {}
            Change::Delete => {
                db.delete(key)?;
            }
            Change::Put { value, expires_at } => db.put(key, value, expires_at)?,
        }
        return Ok(());
    }
    if opt.xx && !opt.get && !opt.keep && opt.until.is_none() {
        let changed = db.replace_if_present(key, value)?;
        out.extend_from_slice(if changed { OK } else { NIL });
        return Ok(());
    }
    db.update_borrowed(key, |old| {
        let change = opt.change(
            out,
            || value,
            old.is_some(),
            old.map(|entry| entry.value),
            old.and_then(|entry| entry.expires_at),
        );
        (change, ())
    })
}

pub(super) fn exists(db: &impl Engine, args: Args<'_>) -> io::Result<i64> {
    let first = args.at(1);
    if args.tail(2).all(|key| key == first) {
        let count = (args.len() - 1) as i64;
        return Ok(if db.contains_key(first)? { count } else { 0 });
    }
    // EXEC already owns the physical write set. Count occurrences, including
    // duplicates, without asking for a value or acquiring another lock.
    if db.is_staged() && db.set_backend().is_some() {
        return args
            .tail(1)
            .try_fold(0i64, |n, key| Ok(n + i64::from(db.contains_key(key)?)));
    }
    with_read_keys(args, |keys| db.count_existing(keys).map(|n| n as i64))
}

// Wide reads have already been routed separately. Keep the wire-only scratch
// array out of the shared dispatcher and use borrowed arguments as-is.
#[inline(always)]
pub(crate) fn with_read_keys<R>(args: Args<'_>, read: impl FnOnce(&[&[u8]]) -> R) -> R {
    if let Args::Borrowed(argv) = args {
        return read(&argv[1..]);
    }
    with_read_keys_wire(args, read)
}

#[inline(never)]
fn with_read_keys_wire<R>(args: Args<'_>, read: impl FnOnce(&[&[u8]]) -> R) -> R {
    let mut keys = [b"".as_slice(); nazo_state::MAX_READ_KEYS];
    let keys = &mut keys[..args.len() - 1];
    for (slot, key) in keys.iter_mut().zip(args.tail(1)) {
        *slot = key;
    }
    read(keys)
}

pub(super) fn expire(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    unit: &[u8],
) -> io::Result<()> {
    let mut nx = false;
    let mut xx = false;
    let mut gt = false;
    let mut lt = false;
    for flag in args.tail(3) {
        if is(flag, b"NX") {
            nx = true;
        } else if is(flag, b"XX") {
            xx = true;
        } else if is(flag, b"GT") {
            gt = true;
        } else if is(flag, b"LT") {
            lt = true;
        } else {
            out.extend_from_slice(b"-ERR Unsupported option ");
            for &byte in flag.iter().take_while(|&&byte| byte != 0) {
                out.push(if matches!(byte, b'\r' | b'\n') {
                    b' '
                } else {
                    byte
                });
            }
            out.extend_from_slice(b"\r\n");
            return Ok(());
        }
    }
    if nx && (xx || gt || lt) {
        error(
            out,
            "-ERR NX and XX, GT or LT options at the same time are not compatible",
        );
        return Ok(());
    }
    if gt && lt {
        error(
            out,
            "-ERR GT and LT options at the same time are not compatible",
        );
        return Ok(());
    }
    let expire_at = match deadline(db.command_time(), unit, args.at(2), false) {
        Ok((at, _)) => at,
        Err(msg) => {
            expiry_error(out, msg, args.at(0));
            return Ok(());
        }
    };
    let key = args.at(1);
    let changed = if nx || xx || gt || lt {
        db.expire_if(key, Some(expire_at), |old| {
            !(nx && old.is_some()
                || xx && old.is_none()
                || gt && old.is_none_or(|at| expire_at <= at)
                || lt && old.is_some_and(|at| expire_at >= at))
        })?
    } else {
        db.expire(key, Some(expire_at))?
    };
    int(out, i64::from(changed));
    Ok(())
}

pub(super) fn expiry_error(out: &mut Vec<u8>, message: &str, verb: &[u8]) {
    if message == TIME {
        out.extend_from_slice(b"-ERR invalid expire time in '");
        out.extend(verb.iter().map(u8::to_ascii_lowercase));
        out.extend_from_slice(b"' command\r\n");
    } else {
        error(out, message);
    }
}

pub(super) fn getex(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let at = match args.len() {
        2 => {
            return db.get(args.at(1), |value| {
                string_bulk(out, value);
            });
        }
        3 if is(args.at(2), b"PERSIST") => None,
        4 if matches_time(args.at(2)) => {
            match deadline(db.command_time(), args.at(2), args.at(3), true) {
                Ok((at, _)) => Some(at),
                Err(msg) => {
                    return db.get(args.at(1), |value| match value {
                        None => out.extend_from_slice(NIL),
                        Some(raw) if decode_string(raw).is_err() => error(out, WRONGTYPE),
                        Some(_) => expiry_error(out, msg, args.at(0)),
                    });
                }
            }
        }
        _ => {
            error(out, SYNTAX);
            return Ok(());
        }
    };
    db.getex(args.at(1), at, out)
}

pub(super) fn counter(
    db: &impl Engine,
    out: &mut Vec<u8>,
    key: &[u8],
    delta: i64,
    subtract: bool,
) -> io::Result<()> {
    db.update_borrowed(key, move |old| {
        let change = match nazo_state::native::counter_value(old.map(|e| e.value), delta, subtract)
        {
            Ok(value) => {
                let start = out.len();
                int(out, value);
                Change::Put {
                    // Store the same canonical digits already emitted between ':' and CRLF.
                    value: &out[start + 1..out.len() - 2],
                    expires_at: old.and_then(|entry| entry.expires_at),
                }
            }
            Err(msg) => {
                out.push(b'-');
                error(out, &msg.to_string());
                Change::Keep
            }
        };
        (change, ())
    })
}
