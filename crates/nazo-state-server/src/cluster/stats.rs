//! Default Redis slot diagnostics, computed on demand without per-key counters.
use super::{
    Args, Cluster, Codec, DecimalI64, Engine, RespVersion, SLOT_COUNT, array, fail, io, resp, slot,
};

const DUPLICATE: &str = "Multiple filters of the same type are disallowed.";
const LIMIT: &str = "Limit has to lie in between 1 and 16384 (maximum number of slots).";

enum Selection {
    Range(u16, u16),
    Ordered { ascending: bool, limit: usize },
}

fn number(raw: &[u8]) -> Option<u16> {
    DecimalI64::decode(raw)
        .ok()
        .and_then(|n| u16::try_from(n).ok())
}

fn selection(a: Args<'_>) -> Result<Selection, String> {
    if a.at(2).eq_ignore_ascii_case(b"SLOTSRANGE") && a.len() == 5 {
        let slot = |raw| {
            number(raw)
                .filter(|n| usize::from(*n) < SLOT_COUNT)
                .ok_or("Invalid or out of range slot")
        };
        let (first, last) = (slot(a.at(3))?, slot(a.at(4))?);
        if first > last {
            return Err(format!(
                "Start slot number {first} is greater than end slot number {last}"
            ));
        }
        return Ok(Selection::Range(first, last));
    }
    if !a.at(2).eq_ignore_ascii_case(b"ORDERBY") {
        return Err(
            "unknown subcommand or wrong number of arguments for 'SLOT-STATS'. Try CLUSTER HELP."
                .into(),
        );
    }
    if !a.at(3).eq_ignore_ascii_case(b"KEY-COUNT") {
        return Err("Unrecognized sort metric for ORDERBY.".into());
    }
    let (mut ascending, mut limit) = (None, None);
    let mut rest = a.tail(4);
    while let Some(arg) = rest.next() {
        if arg.eq_ignore_ascii_case(b"LIMIT") {
            if limit.is_some() {
                return Err(DUPLICATE.into());
            }
            let raw = rest.next().ok_or("syntax error")?;
            limit = Some(
                number(raw)
                    .map(usize::from)
                    .filter(|n| (1..=SLOT_COUNT).contains(n))
                    .ok_or(LIMIT)?,
            );
        } else if arg.eq_ignore_ascii_case(b"ASC") || arg.eq_ignore_ascii_case(b"DESC") {
            if ascending
                .replace(arg.eq_ignore_ascii_case(b"ASC"))
                .is_some()
            {
                return Err(DUPLICATE.into());
            }
        } else {
            return Err("syntax error".into());
        }
    }
    Ok(Selection::Ordered {
        ascending: ascending.unwrap_or(false),
        limit: limit.unwrap_or(SLOT_COUNT),
    })
}

impl Cluster {
    pub(super) fn slot_stats(
        &self,
        db: &impl Engine,
        a: Args<'_>,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if a.len() < 4 {
            resp::wrong_arity(out, b"cluster|slot-stats");
            return Ok(());
        }
        let query = match selection(a) {
            Ok(q) => q,
            Err(msg) => {
                fail(out, &msg);
                return Ok(());
            }
        };
        db.command_scope(|read| {
            // Take a copy of the local bitmap under the normal storage ->
            // topology lock order. Don't hold the bus lock while counting.
            let bitmap = {
                let source = self.state_source();
                let state = source.lock().unwrap();
                state
                    .own
                    .master
                    .as_ref()
                    .and_then(|id| state.nodes.get(id))
                    .unwrap_or(&state.own)
                    .slots
                    .clone()
            };
            let (lo, hi) = match query {
                Selection::Range(lo, hi) => (lo, hi),
                _ => (0, SLOT_COUNT as u16 - 1),
            };
            let mut slots = (lo..=hi)
                .filter(|n| bitmap[usize::from(*n) / 8] & (1 << (*n % 8)) != 0)
                .collect::<Vec<_>>();
            if slots.is_empty() {
                array(out, 0);
                return Ok((Vec::new(), ()));
            }
            let mut counts = vec![0i64; usize::from(hi - lo) + 1];
            read.visit_stored_keys(&mut |physical| {
                if let Some(key) = nazo_state::DatabaseId(0).logical_key(physical)
                    && let Some(n) = slot(key).checked_sub(lo)
                    && let Some(value) = counts.get_mut(usize::from(n))
                {
                    *value += 1;
                }
                Ok(())
            })?;
            let count = |n: u16| counts[usize::from(n - lo)];
            if let Selection::Ordered { ascending, limit } = query {
                slots.sort_unstable_by_key(|&n| (if ascending { count(n) } else { -count(n) }, n));
                slots.truncate(limit);
            }
            array(out, slots.len());
            for n in slots {
                array(out, 2);
                resp::int(out, i64::from(n));
                resp::map_header(out, 1, v);
                resp::bulk(out, Some(b"key-count"));
                resp::int(out, count(n));
            }
            Ok((Vec::new(), ()))
        })
    }
}
