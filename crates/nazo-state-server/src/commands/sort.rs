use super::{
    Adapter, Args, Engine, NativeBackend, RespVersion, count, int, integer, invalid, io, item, resp,
};
use nazo_state::native::{SortOptions, sort_changes};

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<bool> {
    if !matches!(name, b"SORT" | b"SORT_RO") {
        return Ok(false);
    }
    if args.len() < 2 {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let (mut options, get) = parse_options(args, name, |pattern, by| {
        validate_pattern(engine, args, pattern, by)
    })?;
    options.get = &get;
    let now = Adapter(engine).native_time_millis();
    let stored = engine.indexed_scope(now, options.destination.as_slice(), |read| {
        let plan = sort_changes(read, args.at(1), options, now, engine.lazy_expiry_enabled())?;
        let result = plan.values.map(|values| {
            if options.destination.is_some() {
                int(out, values.len() as i64);
            } else {
                count(out, b'*', values.len());
                for value in &values {
                    item(out, value.as_deref(), version);
                }
            }
            values.len()
        });
        Ok((plan.changes, result))
    })??;
    if stored != 0
        && let Some(destination) = options.destination
    {
        engine.list_pushed(destination);
    }
    Ok(true)
}

fn validate_pattern(
    engine: &impl Engine,
    args: Args<'_>,
    pattern: &[u8],
    by: bool,
) -> io::Result<()> {
    if engine.cluster_mode()
        && (by || pattern != b"#")
        && crate::hash_slot::pattern_slot(pattern) != Some(crate::hash_slot::slot(args.at(1)))
    {
        return Err(invalid(if by {
            "ERR BY option of SORT denied in Cluster mode when keys formed by the pattern may be in different slots."
        } else {
            "ERR GET option of SORT denied in Cluster mode when keys formed by the pattern may be in different slots."
        }));
    }
    if !crate::acl::unrestricted_keys(args, 1) {
        return Err(invalid(if by {
            "ERR BY option of SORT denied due to insufficient ACL permissions."
        } else {
            "ERR GET option of SORT denied due to insufficient ACL permissions."
        }));
    }
    Ok(())
}

pub(super) fn parse_options<'a>(
    args: Args<'a>,
    name: &[u8],
    mut validate: impl FnMut(&'a [u8], bool) -> io::Result<()>,
) -> io::Result<(SortOptions<'a>, Vec<&'a [u8]>)> {
    let mut options = SortOptions::default();
    let mut get = Vec::new();
    let mut tokens = args.tail(2);
    let syntax = || invalid("ERR syntax error");
    while let Some(token) = tokens.next() {
        if token.eq_ignore_ascii_case(b"ASC") {
            options.descending = false;
        } else if token.eq_ignore_ascii_case(b"DESC") {
            options.descending = true;
        } else if token.eq_ignore_ascii_case(b"ALPHA") {
            options.alphabetic = true;
        } else if token.eq_ignore_ascii_case(b"LIMIT") {
            let first = tokens.next().ok_or_else(syntax)?;
            let count = tokens.next().ok_or_else(syntax)?;
            options.offset = integer(first)?;
            options.count = integer(count)?;
        } else if token.eq_ignore_ascii_case(b"STORE") && name.eq_ignore_ascii_case(b"SORT") {
            options.destination = Some(tokens.next().ok_or_else(syntax)?);
        } else if token.eq_ignore_ascii_case(b"BY") {
            let pattern = tokens.next().ok_or_else(syntax)?;
            let constant = !pattern
                .iter()
                .take_while(|byte| **byte != 0)
                .any(|byte| *byte == b'*');
            options.by = Some(pattern);
            if constant {
                options.skip_sort = true;
            } else {
                validate(pattern, true)?;
            }
        } else if token.eq_ignore_ascii_case(b"GET") {
            let pattern = tokens.next().ok_or_else(syntax)?;
            validate(pattern, false)?;
            get.push(pattern);
        } else {
            return Err(syntax());
        }
    }
    Ok((options, get))
}
