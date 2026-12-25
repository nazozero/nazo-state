use super::{
    Adapter, Args, Engine, Instant, Native, RespVersion, bulk, count, int, integer, invalid, io,
    resp,
};
use nazo_state::native::{
    Increment, IncrementExpiry, IncrementOptions, IncrementReply, LcsOptions, LongDouble,
};

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let sink = &mut exec.sink;
    let valid = match name {
        b"INCRBYFLOAT" => a.len() == 3,
        b"INCREX" => a.len() >= 2,
        b"SUBSTR" => a.len() == 4,
        b"LCS" => a.len() >= 3,
        b"FLUSHALL" | b"FLUSHDB" => a.len() >= 1,
        b"SWAPDB" => a.len() == 3,
        _ => return Ok(false),
    };
    if !valid {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter::new(engine));
    match name {
        b"INCRBYFLOAT" => {
            let value = db.incrbyfloat(a.at(1), a.at(2))?;
            super::scalar_item(sink, out, Some(value.as_bytes()), ver);
        }
        b"INCREX" => {
            let options = increment_options(a, engine.command_time())?;
            let result = db.increx(a.at(1), options)?;
            match result {
                IncrementReply::Integer { value, applied } => {
                    super::numeric_slice(sink, out, &[value, applied], ver);
                }
                IncrementReply::Float { value, applied } => {
                    #[cfg(feature = "lua")]
                    if let Some(emit) = sink.as_deref_mut() {
                        let mut text = [value.human(), applied.human()];
                        emit(out, crate::engine::ReadReply::DecimalPair(&mut text));
                        return Ok(true);
                    }
                    wire_decimal_pair(out, &[value.human(), applied.human()], ver);
                }
            }
        }
        b"SUBSTR" => {
            let (start, stop) = (integer(a.at(2))?, integer(a.at(3))?);
            Native::new(Adapter::projected(engine)).read_range(a.at(1), start, stop, |bytes| {
                super::scalar_item(sink, out, Some(bytes), ver)
            })?;
        }
        b"LCS" => lcs(engine, a, out, ver, exec)?,
        b"SWAPDB" => {
            if engine.cluster_mode() {
                return Err(invalid("ERR SWAPDB is not allowed in cluster mode"));
            }
            let (first, second) = engine
                .parse_swap_databases(a.at(1), a.at(2))
                .map_err(invalid)?;
            engine.swap_databases(first, second)?;
            out.extend_from_slice(resp::OK);
        }
        b"FLUSHALL" | b"FLUSHDB" => {
            if a.len() > 2
                || a.len() == 2
                    && ![b"SYNC".as_slice(), b"ASYNC"]
                        .iter()
                        .any(|mode| a.at(1).eq_ignore_ascii_case(mode))
            {
                return Err(invalid("ERR syntax error"));
            }
            engine.flush((name == b"FLUSHDB").then_some(nazo_state::DatabaseId(0)))?;
            out.extend_from_slice(resp::OK);
        }
        _ => unreachable!(),
    }
    Ok(true)
}

fn increment_options(a: Args<'_>, now: Instant) -> io::Result<IncrementOptions> {
    let syntax = || invalid("ERR syntax error");
    let mut options = IncrementOptions::default();
    let (mut increment, mut float_amount, mut lower, mut upper, mut expiration) =
        (None, None, None, None, None);
    let mut tokens = a.tail(2);
    while let Some(token) = tokens.next() {
        if token.eq_ignore_ascii_case(b"BYINT") && increment.is_none() && float_amount.is_none() {
            increment = Some(
                integer::<i64>(tokens.next().ok_or_else(syntax)?)
                    .map_err(|_| invalid("ERR Increment is not an integer or out of range"))?,
            );
        } else if token.eq_ignore_ascii_case(b"BYFLOAT")
            && increment.is_none()
            && float_amount.is_none()
        {
            let value = LongDouble::parse(tokens.next().ok_or_else(syntax)?)
                .map_err(|_| invalid("ERR Increment is not a valid float"))?;
            if !value.is_finite() {
                return Err(invalid("ERR BYFLOAT increment cannot be Infinity"));
            }
            float_amount = Some(value);
        } else if token.eq_ignore_ascii_case(b"LBOUND") && lower.is_none() {
            lower = Some(tokens.next().ok_or_else(syntax)?);
        } else if token.eq_ignore_ascii_case(b"UBOUND") && upper.is_none() {
            upper = Some(tokens.next().ok_or_else(syntax)?);
        } else if token.eq_ignore_ascii_case(b"SATURATE") && !options.saturate {
            options.saturate = true;
        } else if token.eq_ignore_ascii_case(b"ENX")
            && !options.expire_if_persistent
            && !matches!(options.expiry, IncrementExpiry::Persist)
        {
            options.expire_if_persistent = true;
        } else if token.eq_ignore_ascii_case(b"PERSIST")
            && expiration.is_none()
            && matches!(options.expiry, IncrementExpiry::Preserve)
            && !options.expire_if_persistent
        {
            options.expiry = IncrementExpiry::Persist;
        } else if [b"EX".as_slice(), b"PX", b"EXAT", b"PXAT"]
            .iter()
            .any(|unit| token.eq_ignore_ascii_case(unit))
            && expiration.is_none()
            && matches!(options.expiry, IncrementExpiry::Preserve)
        {
            expiration = Some((token, tokens.next().ok_or_else(syntax)?));
        } else {
            return Err(syntax());
        }
    }
    options.increment = if let Some(amount) = float_amount {
        let lower = lower
            .map(|value| {
                LongDouble::parse(value).map_err(|_| invalid("ERR LBOUND is not a valid float"))
            })
            .transpose()?
            .unwrap_or(LongDouble::largest().negated());
        let upper = upper
            .map(|value| {
                LongDouble::parse(value).map_err(|_| invalid("ERR UBOUND is not a valid float"))
            })
            .transpose()?
            .unwrap_or(LongDouble::largest());
        if lower > upper {
            return Err(invalid("ERR LBOUND can't be greater than UBOUND"));
        }
        Increment::Float {
            amount,
            lower,
            upper,
        }
    } else {
        let lower = lower
            .map(|value| {
                integer(value).map_err(|_| invalid("ERR LBOUND is not an integer or out of range"))
            })
            .transpose()?
            .unwrap_or(i64::MIN);
        let upper = upper
            .map(|value| {
                integer(value).map_err(|_| invalid("ERR UBOUND is not an integer or out of range"))
            })
            .transpose()?
            .unwrap_or(i64::MAX);
        if lower > upper {
            return Err(invalid("ERR LBOUND can't be greater than UBOUND"));
        }
        Increment::Integer {
            amount: increment.unwrap_or(1),
            lower,
            upper,
        }
    };
    if options.expire_if_persistent && expiration.is_none() {
        return Err(invalid("ERR ENX flag requires an expiration"));
    }
    if let Some((unit, value)) = expiration {
        let (at, _) = crate::engine::deadline(now, unit, value, true).map_err(|error| {
            invalid(if error == "-ERR invalid expire time" {
                "ERR invalid expire time in 'increx' command"
            } else {
                "ERR value is not an integer or out of range"
            })
        })?;
        options.expiry = IncrementExpiry::At(at);
    }
    Ok(options)
}

fn lcs(
    engine: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let sink = &mut exec.sink;
    engine.read_many_dyn(&[a.at(1), a.at(2)], |entries| -> io::Result<()> {
        let strings = nazo_state::native::lcs_strings(entries)?;
        let mut options = LcsOptions::default();
        let mut with_length = false;
        let mut tokens = a.tail(3);
        while let Some(token) = tokens.next() {
            if token.eq_ignore_ascii_case(b"LEN") {
                options.length_only = true;
            } else if token.eq_ignore_ascii_case(b"IDX") {
                options.indexes = true;
            } else if token.eq_ignore_ascii_case(b"WITHMATCHLEN") {
                with_length = true;
            } else if token.eq_ignore_ascii_case(b"MINMATCHLEN") {
                options.minimum_match_length =
                    integer::<i64>(tokens.next().ok_or_else(|| invalid("ERR syntax error"))?)?
                        .max(0) as usize;
            } else {
                return Err(invalid("ERR syntax error"));
            }
        }
        if let Some(work) = exec.budget.collection_work() {
            options.max_temporary_bytes = options
                .max_temporary_bytes
                .min(work.saturating_mul(std::mem::size_of::<u32>()));
        }
        let result =
            nazo_state::native::longest_common_subsequence(strings[0], strings[1], options)?;
        if let Some(limits) = exec.budget.reply_limits() {
            let exceeded = if options.indexes {
                result
                    .matches
                    .len()
                    .saturating_mul(8 + usize::from(with_length))
                    .saturating_add(5)
                    > limits.nodes
                    || result.matches.len().saturating_mul(128).saturating_add(64)
                        > limits.frame_bytes
            } else if options.length_only {
                limits.nodes == 0
            } else {
                result.sequence.len() > limits.value_bytes
                    || result.sequence.len().saturating_add(16) > limits.frame_bytes
            };
            if exceeded {
                return Err(invalid("ERR command reply exceeds budget"));
            }
        }
        if options.indexes {
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                let mut page = Some(result);
                emit(out, crate::engine::ReadReply::Lcs(&mut page, with_length));
                return Ok(());
            }
            wire_lcs(out, &result, with_length, ver);
        } else if options.length_only {
            super::scalar_integer(sink, out, result.length as i64);
        } else {
            super::scalar_item(sink, out, Some(&result.sequence), ver);
        }
        Ok(())
    })?
}

pub(crate) fn wire_lcs(
    out: &mut Vec<u8>,
    result: &nazo_state::native::LcsResult,
    with_length: bool,
    ver: RespVersion,
) {
    count(
        out,
        if ver == RespVersion::Resp3 {
            b'%'
        } else {
            b'*'
        },
        if ver == RespVersion::Resp3 { 2 } else { 4 },
    );
    bulk(out, Some(b"matches"));
    count(out, b'*', result.matches.len());
    for range in &result.matches {
        count(out, b'*', if with_length { 3 } else { 2 });
        for (first, last) in [range.first, range.second] {
            count(out, b'*', 2);
            int(out, first as i64);
            int(out, last as i64);
        }
        if with_length {
            int(out, (range.first.1 - range.first.0 + 1) as i64);
        }
    }
    bulk(out, Some(b"len"));
    int(out, result.length as i64);
}

pub(crate) fn wire_decimal_pair(out: &mut Vec<u8>, values: &[String; 2], v: RespVersion) {
    count(out, b'*', 2);
    for text in values {
        if v == RespVersion::Resp3 {
            out.push(b',');
            out.extend_from_slice(text.as_bytes());
            out.extend_from_slice(b"\r\n");
        } else {
            bulk(out, Some(text.as_bytes()));
        }
    }
}
