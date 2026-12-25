//! Measured command phases. The profile describes this engine's work rather
//! than inventing Redis iterator, worker queue or GIL internals.
use super::{Cursor, aggregate, hybrid, invalid, projection::Sink, query};
#[cfg(feature = "lua")]
use crate::commands::CommandBudget as _;
use crate::{engine::Engine, resp_codec::RespVersion};
use nazo_state::{DatabaseId, native::search::SearchIndex};
use std::{
    io,
    time::{Duration, Instant},
};

pub(super) struct Trace {
    started: Instant,
    previous: Instant,
    phases: Vec<Phase>,
    reads: usize,
    warning: bool,
    #[cfg(feature = "lua")]
    limited: bool,
}
struct Phase {
    kind: &'static str,
    elapsed: Duration,
    processed: usize,
    reads: usize,
    warning: bool,
}
struct ReportOptions {
    version: RespVersion,
    limited: bool,
    hybrid: bool,
}

impl Trace {
    fn new(_limited: bool) -> Self {
        let now = Instant::now();
        Self {
            started: now,
            previous: now,
            phases: Vec::new(),
            reads: 0,
            warning: false,
            #[cfg(feature = "lua")]
            limited: _limited,
        }
    }
    pub fn mark(&mut self, kind: &'static str, processed: usize) {
        let now = Instant::now();
        self.phases.push(Phase {
            kind,
            elapsed: now.duration_since(self.previous),
            processed,
            reads: self.reads,
            warning: self.warning,
        });
        self.reads = 0;
        self.warning = false;
        self.previous = now;
    }
    pub fn index(&mut self, reads: usize, warning: bool) {
        self.reads = self.reads.saturating_add(reads);
        self.warning |= warning;
    }
    fn emit(&self, options: ReportOptions, out: &mut impl Sink) {
        let modern = options.version == RespVersion::Resp3;
        let limited = options.limited;
        map(out, modern, 2);
        label(out, "Shards");
        header(out, b'*', 1);
        if options.hybrid {
            map(out, modern, 2);
            label(out, "SEARCH");
            self.section(modern, limited, "Text query", out);
            label(out, "VSIM");
            self.section(modern, limited, "Vector query", out);
            label(out, "Coordinator");
            self.section(modern, limited, "Coordinator", out);
        } else {
            self.section(modern, limited, "", out);
            label(out, "Coordinator");
            map(out, modern, 0);
        }
    }
    fn section(&self, modern: bool, limited: bool, section: &str, out: &mut impl Sink) {
        let phases: Vec<_> = self
            .phases
            .iter()
            .filter(|phase| match section {
                "" => true,
                "Coordinator" => !matches!(phase.kind, "Text query" | "Vector query"),
                _ => phase.kind == section,
            })
            .collect();
        let total = if matches!(section, "" | "Coordinator") {
            self.previous.duration_since(self.started)
        } else {
            phases.iter().map(|phase| phase.elapsed).sum()
        };
        map(out, modern, 5);
        label(out, "Total profile time");
        number(out, modern, total);
        label(out, "Parsing time");
        number(
            out,
            modern,
            phases
                .iter()
                .filter(|phase| phase.kind == "Parse arguments")
                .map(|phase| phase.elapsed)
                .sum(),
        );
        label(out, "Warning");
        header(out, b'*', 1);
        label(
            out,
            if phases.iter().any(|phase| phase.warning) {
                "Max prefix expansions limit was reached"
            } else {
                "None"
            },
        );
        label(out, "Iterators profile");
        map(out, modern, 3);
        label(out, "Type");
        label(out, "POSTING SET");
        label(out, "Time");
        number(
            out,
            modern,
            phases
                .iter()
                .filter(|phase| {
                    matches!(
                        phase.kind,
                        "Filter and score" | "Text query" | "Vector query"
                    )
                })
                .map(|phase| phase.elapsed)
                .sum(),
        );
        label(out, "Number of reading operations");
        let reads = phases
            .iter()
            .fold(0usize, |sum, phase| sum.saturating_add(phase.reads));
        out.integer(reads.min(i64::MAX as usize) as i64);
        label(out, "Result processors profile");
        header(out, b'*', if limited { 1 } else { phases.len() });
        fn write_phase(
            out: &mut impl Sink,
            modern: bool,
            kind: &str,
            duration: Duration,
            processed: usize,
        ) {
            map(out, modern, 3);
            label(out, "Type");
            label(out, kind);
            label(out, "Time");
            number(out, modern, duration);
            label(out, "Results processed");
            out.integer(processed as i64);
        }
        if limited {
            write_phase(
                out,
                modern,
                "Query",
                total,
                phases.last().map_or(0, |phase| phase.processed),
            );
        } else {
            for phase in phases {
                write_phase(out, modern, phase.kind, phase.elapsed, phase.processed);
            }
        }
    }
}

fn map(out: &mut impl Sink, modern: bool, count: usize) {
    header(
        out,
        if modern { b'%' } else { b'*' },
        if modern { count } else { count * 2 },
    );
}
fn label(out: &mut impl Sink, value: &str) {
    out.text(b'+', value.as_bytes());
}
fn header(out: &mut impl Sink, kind: u8, count: usize) {
    out.aggregate(kind, count);
}
fn number(out: &mut impl Sink, modern: bool, duration: Duration) {
    let value = (duration.as_secs_f64() * 1000.).to_string();
    out.text(if modern { b',' } else { b'$' }, value.as_bytes());
}

#[cfg(feature = "lua")]
pub(crate) struct ProfileView<'a> {
    pub(crate) result: crate::engine::ReadReply<'a>,
    pub(crate) trace: super::projection::ProjectionPage,
    pub(crate) hybrid: bool,
    pub(crate) bound: usize,
}

#[cfg(feature = "lua")]
impl ProfileView<'_> {
    pub(crate) fn append(self, out: &mut Vec<u8>, version: RespVersion) {
        let modern = version == RespVersion::Resp3;
        if self.hybrid {
            let start = out.len();
            self.result.append(out, version);
            debug_assert!(out[start..].starts_with(if modern { b"%4\r\n" } else { b"*8\r\n" }));
            out[start + 1] = if modern { b'5' } else { b'9' };
        } else {
            if modern {
                out.extend_from_slice(b"%2\r\n+Results\r\n");
            } else {
                header(out, b'*', 2);
            }
            self.result.append(out, version);
        }
        if modern {
            out.extend_from_slice(b"+Profile\r\n");
        }
        self.trace.append(out);
    }
}

#[cfg(feature = "lua")]
pub(super) fn emit_projected<'a>(
    trace: &mut Trace,
    hybrid: bool,
    version: RespVersion,
    out: &mut Vec<u8>,
    read: crate::engine::ReadReply<'a>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    use crate::engine::ReadReply;
    let limits = execution
        .budget
        .reply_limits()
        .unwrap_or(crate::commands::ReplyLimits::SERVICE);
    let bound = match &read {
        ReadReply::SearchProjection(page) => page.as_ref().map(|p| p.bound()),
        ReadReply::SearchFields(page) => page.wire_bound(version, limits),
        ReadReply::SearchIds(page) => page.wire_bound(version, limits),
        ReadReply::SearchAggregate(page) => page.as_ref().map(|p| p.bound),
        ReadReply::Hybrid(page) => page.as_ref().map(|p| p.bound),
        _ => None,
    }
    .ok_or_else(|| invalid("ERR search profile result exceeds budget"))?;
    let remaining = limits
        .frame_bytes
        .checked_sub(bound.saturating_add(64))
        .ok_or_else(|| invalid("ERR search profile result exceeds budget"))?;
    let mut diagnostic = super::projection::ProjectionPage::new(
        crate::commands::ReplyLimits {
            frame_bytes: remaining,
            ..limits
        },
        execution.budget.collection_work().unwrap_or(usize::MAX),
    );
    trace.emit(
        ReportOptions {
            version,
            limited: trace.limited,
            hybrid,
        },
        &mut diagnostic,
    );
    let trace = diagnostic.finish()?;
    let bound = bound.saturating_add(trace.bound()).saturating_add(64);
    let result = ReadReply::SearchProfile(Box::new(ProfileView {
        result: read,
        trace,
        hybrid,
        bound,
    }));
    if let Some(emit) = execution.sink.as_deref_mut() {
        emit(out, result);
    } else {
        result.append(out, version);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    db: &impl Engine,
    id: DatabaseId,
    index: &mut SearchIndex,
    mut c: Cursor<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let kind = c.get()?;
    if ![b"SEARCH".as_slice(), b"AGGREGATE", b"HYBRID"]
        .iter()
        .any(|name| kind.eq_ignore_ascii_case(name))
    {
        return Err(invalid("No `SEARCH`, `AGGREGATE`, or `HYBRID` provided"));
    }
    let limited = c.eat(b"LIMITED");
    if !c.eat(b"QUERY") {
        return Err(invalid("The QUERY keyword is expected"));
    }
    let mut trace = Trace::new(limited);

    #[cfg(feature = "lua")]
    if execution.sink.is_some() || execution.budget.reply_limits().is_some() {
        if kind.eq_ignore_ascii_case(b"SEARCH") {
            return query::execute_profile_with_budget(
                db,
                id,
                index,
                c,
                version,
                out,
                settings,
                Some(&mut trace),
                execution,
            );
        }
        if kind.eq_ignore_ascii_case(b"AGGREGATE") {
            let values = aggregate::execute_with_budget(
                db,
                id,
                index,
                c,
                settings,
                Some(&mut trace),
                execution.budget,
            )?;
            if values.page.is_some() {
                return Err(invalid("FT.PROFILE does not support cursor"));
            }
            let count = values.rows.len();
            trace.mark("Project", count);
            let bound = aggregate::reply_bound(
                &values.rows,
                version,
                false,
                execution
                    .budget
                    .reply_limits()
                    .unwrap_or(crate::commands::ReplyLimits::SERVICE),
            )?;
            let mut page = Some(aggregate::AggregatePage {
                rows: values.rows,
                total: values.total,
                prefix_expansions_limited: values.prefix_expansions_limited,
                cursor: None,
                bound,
            });
            return emit_projected(
                &mut trace,
                false,
                version,
                out,
                crate::engine::ReadReply::SearchAggregate(&mut page),
                execution,
            );
        }
        return hybrid::execute_with_budget(
            db,
            id,
            index,
            c,
            version,
            out,
            settings,
            Some(&mut trace),
            execution,
        );
    }
    let _ = execution;
    let mut result = Vec::new();
    if kind.eq_ignore_ascii_case(b"SEARCH") {
        query::execute_profile_with_budget(
            db,
            id,
            index,
            c,
            version,
            &mut result,
            settings,
            Some(&mut trace),
            execution,
        )?;
    } else if kind.eq_ignore_ascii_case(b"AGGREGATE") {
        let values = aggregate::execute_with_budget(
            db,
            id,
            index,
            c,
            settings,
            Some(&mut trace),
            execution.budget,
        )?;
        if values.page.is_some() {
            return Err(invalid("FT.PROFILE does not support cursor"));
        }
        let count = values.rows.len();
        aggregate::emit(
            &values.rows,
            values.total,
            values.prefix_expansions_limited,
            version,
            &mut result,
        )?;
        trace.mark("Serialize", count);
    } else {
        hybrid::execute_with_budget(
            db,
            id,
            index,
            c,
            version,
            &mut result,
            settings,
            Some(&mut trace),
            execution,
        )?;
    }
    let modern = version == RespVersion::Resp3;
    let hybrid = kind.eq_ignore_ascii_case(b"HYBRID");
    if hybrid {
        // HYBRID appends the profile to its result-map envelope; SEARCH and
        // AGGREGATE wrap their result separately.
        header(
            out,
            if modern { b'%' } else { b'*' },
            if modern { 5 } else { 9 },
        );
        debug_assert!(result.starts_with(if modern { b"%4\r\n" } else { b"*8\r\n" }));
        out.extend_from_slice(&result[4..]);
    } else {
        if modern {
            out.extend_from_slice(b"%2\r\n+Results\r\n");
        } else {
            header(out, b'*', 2);
        }
        out.extend_from_slice(&result);
    }
    if modern {
        out.extend_from_slice(b"+Profile\r\n");
    }
    trace.emit(
        ReportOptions {
            version,
            limited,
            hybrid,
        },
        out,
    );
    if out.len() > crate::limits::MAX_FRAME {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    Ok(())
}
