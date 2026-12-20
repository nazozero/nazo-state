//! Instance-local MONITOR subscribers. Frames share their bytes and use the
//! same bounded client output queue and wakeup path as cache invalidations.
use super::Record;
use crate::resp::Args;
use std::{
    cell::Cell,
    collections::BTreeMap,
    fmt::Write,
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(crate) struct Hub {
    active: AtomicBool,
    modes: OnceLock<crate::modes::Modes>,
    subscribers: Mutex<BTreeMap<i64, Weak<Record>>>,
}
impl Hub {
    pub(crate) fn bind_modes(&self, modes: &crate::modes::Modes) {
        let _ = self.modes.set(modes.clone());
    }
    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn enable(&self, record: &Arc<Record>) -> bool {
        let mut subscribers = self.subscribers.lock().unwrap();
        if record.monitor.swap(true, Ordering::AcqRel) {
            return false;
        }
        subscribers.insert(record.id, Arc::downgrade(record));
        if let Some(modes) = self.modes.get() {
            modes.set(crate::modes::MONITOR, Ordering::Release);
        }
        self.active.store(true, Ordering::Release);
        true
    }
    pub(crate) fn disable(&self, record: &Record) {
        record.monitor.store(false, Ordering::Release);
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.remove(&record.id);
        let active = !subscribers.is_empty();
        if let Some(modes) = self.modes.get() {
            modes.set_to(crate::modes::MONITOR, active, Ordering::Release);
        }
        self.active.store(active, Ordering::Release);
    }
    pub(crate) fn feed(&self, record: &Record, args: Args<'_>, database: Option<u64>) {
        if !self.active() {
            return;
        }
        let Some((name, metadata)) = crate::commands::acl_metadata(args) else {
            return;
        };
        let arity = metadata.arity;
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            return;
        }
        if metadata.family && !name.contains('|') && !(name == "command" && args.len() == 1) {
            return;
        }
        let flags = metadata.details().flags();
        if flags
            .iter()
            .any(|&flag| flag == "admin" || flag == "internal" || flag == "skip_monitor")
        {
            return;
        }
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|_, subscriber| {
            subscriber.upgrade().is_some_and(|subscriber| {
                subscriber.monitor.load(Ordering::Acquire)
                    && !subscriber.closed.load(Ordering::Acquire)
            })
        });
        if subscribers.is_empty() {
            if let Some(modes) = self.modes.get() {
                modes.clear(crate::modes::MONITOR, Ordering::Release);
            }
            self.active.store(false, Ordering::Release);
            return;
        }
        let frame: Arc<[u8]> = render(record, args, database).into();
        for subscriber in subscribers.values().filter_map(Weak::upgrade) {
            subscriber.push(frame.clone());
        }
    }
}

fn render(record: &Record, args: Args<'_>, database: Option<u64>) -> Vec<u8> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let fields = record.fields.lock().unwrap();
    let database = database.unwrap_or(fields.db);
    let mut prefix = format!("+{}.{:06} [{database} ", now.as_secs(), now.subsec_micros());
    if let Some(address) = fields.remote {
        write!(&mut prefix, "{address}] ").unwrap();
    } else {
        prefix.push_str("?:0] ");
    }
    drop(fields);
    let mut out = prefix.into_bytes();
    for (index, arg) in args.tail(0).enumerate() {
        if index != 0 {
            out.push(b' ');
        }
        quoted(
            &mut out,
            if crate::diagnostics::redacted(args, index) {
                b"(redacted)"
            } else {
                arg
            },
        );
    }
    out.extend_from_slice(b"\r\n");
    out
}
pub(crate) fn quoted(out: &mut Vec<u8>, bytes: &[u8]) {
    const HEX: &[u8] = b"0123456789abcdef";
    out.push(b'"');
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', byte]),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            7 => out.extend_from_slice(b"\\a"),
            8 => out.extend_from_slice(b"\\b"),
            32..=126 => out.push(byte),
            _ => out.extend_from_slice(&[
                b'\\',
                b'x',
                HEX[(byte >> 4) as usize],
                HEX[(byte & 15) as usize],
            ]),
        }
    }
    out.push(b'"');
}

type Key = (usize, usize);
thread_local! { static OWNER: Cell<Option<Key>> = const { Cell::new(None) }; }
fn key(args: Args<'_>) -> Key {
    (args.at(0).as_ptr() as usize, args.len())
}
pub(crate) fn owned(args: Args<'_>) -> bool {
    OWNER.get() == Some(key(args))
}
/// EXEC control commands do not all pass through the data-command dispatcher.
/// This guard gives every executed child one observation, including early exits.
pub(crate) struct Command<'a> {
    args: Args<'a>,
    database: Cell<u64>,
    previous: Option<Key>,
    enabled: bool,
    thread: PhantomData<Rc<()>>,
}
impl<'a> Command<'a> {
    pub(crate) fn enter(args: Args<'a>, database: u64) -> Self {
        let enabled = crate::diagnostics::monitored();
        let previous = if enabled {
            OWNER.replace(Some(key(args)))
        } else {
            None
        };

        Self {
            args,
            database: Cell::new(database),
            previous,
            enabled,
            thread: PhantomData,
        }
    }
    pub(crate) fn database(&self, database: u64) {
        self.database.set(database);
    }
}
impl Drop for Command<'_> {
    fn drop(&mut self) {
        if self.enabled {
            crate::diagnostics::monitor_event(self.args, Some(self.database.get()));
            OWNER.set(self.previous);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/monitor.rs"]
mod tests;
