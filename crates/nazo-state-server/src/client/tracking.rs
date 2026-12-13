//! Client-side cache registrations. Publication and read admission share one
//! short lock, always below storage locks; no callback re-enters the store.
use super::{Record, Registry};
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::{KeyObserver, KeyPublication};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    io,
    mem::ManuallyDrop,
    ops::Bound::{Included, Unbounded},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

type Key = Arc<[u8]>;
#[cfg(feature = "lua")]
type LuaBudget = omnilua::MemoryReservation;
#[cfg(not(feature = "lua"))]
type LuaBudget = ();
type Broadcast = BTreeMap<(Key, u64), BTreeMap<Key, i64>>;
#[derive(Clone, Copy, Default)]
pub(crate) struct Origin {
    pub(crate) first: i64,
    pub(crate) last: i64,
}
thread_local! {
    static CURRENT: RefCell<Option<Changes>> = const { RefCell::new(None) };
    static IGNORE: Cell<usize> = const { Cell::new(0) };
    static ORIGIN: Cell<Origin> = const { Cell::new(Origin { first: 0, last: 0 }) };
}
struct Changes {
    hub: Arc<Hub>,
    record: Arc<Record>,
    broadcast: Broadcast,
    atomic: Option<Log>,
}
struct Log {
    client: Option<Client>,
    events: Vec<Event>,
    physical: Vec<(Key, Origin)>,
    #[cfg(feature = "lua")]
    budgets: Vec<LuaBudget>,
}
enum Event {
    Read(Vec<Key>),
    Write(Key, Origin),
    Flush,
    Configure(Option<Client>),
    Ignored(Key),
}
pub(crate) struct Scope {
    // Active scopes take this owner back into CURRENT before broadcasting;
    // inactive scopes never own a predecessor. Every exit therefore leaves
    // None, including an unwind from broadcast. Avoid redundant field glue.
    previous: ManuallyDrop<Option<Changes>>,
    origin: Origin,
    active: bool,
}
pub(crate) struct Atomic(bool);
pub(crate) struct Ignore;
pub(crate) fn ignore() -> Ignore {
    IGNORE.set(IGNORE.get() + 1);
    Ignore
}
impl Drop for Ignore {
    fn drop(&mut self) {
        IGNORE.set(IGNORE.get() - 1);
    }
}
#[cfg(feature = "search")]
pub(crate) struct OriginScope(Origin);
#[cfg(feature = "search")]
pub(crate) fn origin() -> Origin {
    ORIGIN.get()
}
#[cfg(feature = "search")]
pub(crate) fn origins(value: Origin) -> OriginScope {
    OriginScope(ORIGIN.replace(value))
}
#[cfg(feature = "search")]
impl Drop for OriginScope {
    fn drop(&mut self) {
        ORIGIN.set(self.0);
    }
}
impl Drop for Scope {
    #[inline(always)]
    fn drop(&mut self) {
        if self.active {
            self.finish();
        }
    }
}
impl Scope {
    #[inline(never)]
    fn finish(&mut self) {
        let changes = CURRENT.replace(self.previous.take()).unwrap();
        ORIGIN.set(self.origin);
        changes.hub.broadcast(changes.broadcast);
    }
}
/// An atomic command's logical history is published by the storage hook. Drop
/// discards a rejected history, including its speculative tracking settings.
pub(crate) fn atomic() -> Atomic {
    Atomic(CURRENT.with_borrow_mut(|current| {
        let Some(current) = current else { return false };
        if current.atomic.is_some() {
            return false;
        }
        let client = current
            .hub
            .state
            .lock()
            .unwrap()
            .clients
            .get(&current.record.id)
            .cloned();
        current.atomic = Some(Log {
            client,
            events: Vec::new(),
            physical: Vec::new(),
            #[cfg(feature = "lua")]
            budgets: Vec::new(),
        });
        true
    }))
}
impl Drop for Atomic {
    fn drop(&mut self) {
        if self.0 {
            CURRENT.with_borrow_mut(|current| {
                if let Some(c) = current {
                    c.atomic = None;
                }
            });
        }
    }
}
pub(crate) fn atomic_active() -> bool {
    CURRENT.with_borrow(|current| current.as_ref().is_some_and(|c| c.atomic.is_some()))
}
/// Called exactly after the outer atomic publication, with every storage guard
/// still held. Nested staged commands only add events and never call this hook.
pub(crate) fn published() {
    CURRENT.with_borrow_mut(|current| {
        if let Some(current) = current
            && let Some(log) = current.atomic.take()
        {
            current
                .hub
                .replay(&current.record, log, &mut current.broadcast);
        }
    });
}
/// Capacity and owned key bytes are charged before a staged row changes.
/// A rejected edit drops its token without changing cache registrations.
#[derive(Default)]
pub(crate) struct Change(Option<(Event, LuaBudget)>);
#[cfg(feature = "lua")]
fn event_budget(payload: usize) -> LuaBudget {
    // Vec's initial capacity and geometric spare capacity are bounded by four
    // slots per live event; the reservation stays with that event until commit.
    let bytes = payload
        .saturating_add(4 * (std::mem::size_of::<Event>() + std::mem::size_of::<LuaBudget>()));
    omnilua::MemoryReservation::for_current(bytes)
}
pub(crate) fn prepare_change(key: &[u8], physical: bool) -> Change {
    let Some(key) = (if physical { logical(key) } else { Some(key) }) else {
        return Change::default();
    };
    CURRENT.with_borrow_mut(|current| {
        let Some(log) = current.as_mut().and_then(|c| c.atomic.as_mut()) else {
            return Change::default();
        };
        let ignored = IGNORE.get() != 0;
        if log.events.last().is_some_and(|event| match event {
            Event::Write(previous, _) => !ignored && previous.as_ref() == key,
            Event::Ignored(previous) => ignored && previous.as_ref() == key,
            Event::Flush => ignored,
            _ => false,
        }) {
            return Change::default();
        }
        #[cfg(feature = "lua")]
        let _budget = event_budget(key.len().saturating_add(2 * std::mem::size_of::<usize>()));
        log.events.reserve(1);
        #[cfg(feature = "lua")]
        log.budgets.reserve(1);
        let event = if ignored {
            Event::Ignored(Arc::from(key))
        } else {
            Event::Write(Arc::from(key), ORIGIN.get())
        };
        #[cfg(feature = "lua")]
        {
            Change(Some((event, _budget)))
        }
        #[cfg(not(feature = "lua"))]
        {
            Change(Some((event, ())))
        }
    })
}
impl Change {
    pub(crate) fn commit(mut self) {
        if let Some((event, _budget)) = self.0.take() {
            CURRENT.with_borrow_mut(|current| {
                if let Some(log) = current.as_mut().and_then(|c| c.atomic.as_mut()) {
                    log.events.push(event);
                    #[cfg(feature = "lua")]
                    log.budgets.push(_budget);
                }
            });
        }
    }
}
pub(crate) fn flushed() {
    CURRENT.with_borrow_mut(|current| {
        if let Some(current) = current
            && let Some(log) = &mut current.atomic
        {
            #[cfg(feature = "lua")]
            let _budget = event_budget(0);
            log.events.push(Event::Flush);
            #[cfg(feature = "lua")]
            log.budgets.push(_budget);
        }
    });
}
#[cfg(feature = "search")]
pub(crate) fn flush_broadcast() {
    CURRENT.with_borrow_mut(|current| {
        if let Some(current) = current {
            current
                .hub
                .broadcast(std::mem::take(&mut current.broadcast));
        }
    });
}
pub(crate) fn command_current(
    db: &impl Engine,
    registry: &Registry,
    args: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let context =
        CURRENT.with_borrow(|current| current.as_ref().map(|c| (c.hub.clone(), c.record.clone())));
    if let Some((hub, record)) = context {
        hub.command(db, registry, &record, args, out)
    } else {
        Ok(false)
    }
}
fn logical(physical: &[u8]) -> Option<&[u8]> {
    if physical.first() == Some(&255) {
        physical.get(9..)
    } else {
        Some(physical)
    }
}

/// A pending read is registered before taking data locks. Own lazy expiry can
/// invalidate an older cache entry but does not invalidate the unfinished read.
/// A concurrent writer retires that read and queues a push after its response.
// Every active exit takes the state before callbacks. None has no owners, and
// requires neither the active helpers nor a second generated field drop.
pub(crate) struct Read(ManuallyDrop<Reading>);
enum Reading {
    None,
    Staged(Vec<Key>, LuaBudget),
    Pending {
        hub: Arc<Hub>,
        client: i64,
        ticket: u64,
        keys: Vec<Key>,
    },
}
#[inline(always)]
pub(crate) fn read(args: Args<'_>, staged: bool) -> Read {
    let eligible = CURRENT.with_borrow(|current| {
        current.as_ref().is_some_and(|c| {
            if staged {
                c.atomic.is_some()
            } else {
                c.record.tracking.load(Ordering::Relaxed)
            }
        })
    });
    if !eligible {
        return Read::new(Reading::None);
    }
    read_active(args, staged)
}
#[inline(never)]
fn read_active(args: Args<'_>, staged: bool) -> Read {
    let Some((keys, _budget)) = command_keys(args) else {
        return Read::new(Reading::None);
    };
    CURRENT.with_borrow(|current| {
        let Some(current) = current else {
            return Read::new(Reading::None);
        };
        if staged && current.atomic.is_some() {
            #[cfg(feature = "lua")]
            {
                return Read::new(Reading::Staged(keys, _budget));
            }
            #[cfg(not(feature = "lua"))]
            {
                return Read::new(Reading::Staged(keys, ()));
            }
        }
        current.hub.begin_read(current.record.id, keys)
    })
}
fn command_keys(args: Args<'_>) -> Option<(Vec<Key>, LuaBudget)> {
    let (_, metadata) = crate::commands::acl_metadata(args)?;
    let arity = metadata[1].as_i64()?;
    if arity >= 0 && args.len() != arity as usize || arity < 0 && args.len() < (-arity) as usize {
        return None;
    }
    let flags = metadata[2].as_array()?;
    if !flags.iter().any(|f| f == "readonly")
        || flags.iter().any(|f| f == "pubsub")
        || [b"EVAL_RO".as_slice(), b"EVALSHA_RO", b"FCALL_RO"]
            .iter()
            .any(|v| args.at(0).eq_ignore_ascii_case(v))
    {
        return None;
    }
    let raw = crate::commands::key_arguments(args, 0).ok()?;
    if raw.is_empty() {
        return None;
    }
    #[cfg(feature = "lua")]
    let payload = raw
        .iter()
        .fold(0usize, |sum, (key, _)| {
            sum.saturating_add(key.len())
                .saturating_add(2 * std::mem::size_of::<usize>())
        })
        .saturating_add(raw.len().saturating_mul(4 * std::mem::size_of::<Key>()));
    #[cfg(feature = "lua")]
    let _budget = event_budget(payload);
    let mut keys: Vec<Key> = raw.into_iter().map(|(key, _)| Arc::from(key)).collect();
    keys.sort_unstable();
    keys.dedup();
    #[cfg(feature = "lua")]
    {
        Some((keys, _budget))
    }
    #[cfg(not(feature = "lua"))]
    {
        Some((keys, ()))
    }
}
impl Read {
    #[inline(always)]
    fn new(state: Reading) -> Self {
        Self(ManuallyDrop::new(state))
    }
    #[inline(always)]
    pub(crate) fn finish(mut self, success: bool) {
        if !matches!(&*self.0, Reading::None) {
            self.finish_active(success);
        }
    }
    #[inline(never)]
    fn finish_active(&mut self, success: bool) {
        match std::mem::replace(&mut *self.0, Reading::None) {
            Reading::None => {}
            Reading::Staged(keys, _budget) => {
                if success {
                    CURRENT.with_borrow_mut(|current| {
                        if let Some(c) = current
                            && let Some(log) = &mut c.atomic
                        {
                            if let Some(Event::Read(previous)) = log.events.last_mut() {
                                if keys.iter().any(|key| previous.binary_search(key).is_err()) {
                                    previous.extend(keys);
                                    previous.sort_unstable();
                                    previous.dedup();
                                    #[cfg(feature = "lua")]
                                    log.budgets.push(_budget);
                                }
                            } else {
                                log.events.push(Event::Read(keys));
                                #[cfg(feature = "lua")]
                                log.budgets.push(_budget);
                            }
                        }
                    });
                }
            }
            Reading::Pending {
                hub,
                client,
                ticket,
                keys,
            } => hub.end_read(client, ticket, keys, success),
        }
    }
}
impl Drop for Read {
    #[inline(always)]
    fn drop(&mut self) {
        if !matches!(&*self.0, Reading::None) {
            self.cancel_active();
        }
    }
}
impl Read {
    #[inline(never)]
    fn cancel_active(&mut self) {
        if let Reading::Pending {
            hub,
            client,
            ticket,
            keys,
        } = std::mem::replace(&mut *self.0, Reading::None)
        {
            hub.end_read(client, ticket, keys, false);
        }
    }
}

#[derive(Clone, Default)]
struct Client {
    record: Weak<Record>,
    redirect: i64,
    recipient: Weak<Record>,
    bcast: bool,
    mode: u8,
    noloop: bool,
    caching: bool,
    broken: bool,
    prefixes: BTreeSet<Key>,
}
impl Client {
    fn remembers(&self) -> bool {
        !self.bcast
            && match self.mode {
                1 => self.caching,
                2 => !self.caching,
                _ => true,
            }
    }
}
#[derive(Default)]
struct Slot {
    clients: BTreeSet<i64>,
    pending: BTreeMap<i64, (u64, bool)>,
}
impl Slot {
    fn empty(&self) -> bool {
        self.clients.is_empty() && self.pending.is_empty()
    }
}
struct Prefix {
    generation: u64,
    clients: BTreeSet<i64>,
}
#[derive(Default)]
struct State {
    clients: BTreeMap<i64, Client>,
    keys: HashMap<Key, Slot>,
    prefixes: BTreeMap<Key, Prefix>,
    serial: u64,
    observer: Option<Arc<KeyObserver>>,
    preparations: usize,
}
impl State {
    fn serial(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    fn configure(&mut self, id: i64, next: Option<Client>) {
        let old = self.clients.remove(&id);
        if let Some(old) = &old {
            for prefix in &old.prefixes {
                if next.as_ref().is_some_and(|c| c.prefixes.contains(prefix)) {
                    continue;
                }
                if let Some(row) = self.prefixes.get_mut(prefix) {
                    row.clients.remove(&id);
                    if row.clients.is_empty() {
                        self.prefixes.remove(prefix);
                    }
                }
            }
        }
        if let Some(next) = next {
            for prefix in &next.prefixes {
                if !self.prefixes.contains_key(prefix) {
                    let generation = self.serial();
                    self.prefixes.insert(
                        prefix.clone(),
                        Prefix {
                            generation,
                            clients: BTreeSet::new(),
                        },
                    );
                }
                self.prefixes.get_mut(prefix).unwrap().clients.insert(id);
            }
            self.clients.insert(id, next);
        }
    }
}
pub(crate) struct Hub {
    state: Mutex<State>,
    enabled: AtomicBool,
    registered: AtomicBool,
    initialize: Mutex<()>,
    max_keys: AtomicUsize,
}
impl Default for Hub {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            enabled: AtomicBool::new(false),
            registered: AtomicBool::new(false),
            initialize: Mutex::new(()),
            max_keys: AtomicUsize::new(1_000_000),
        }
    }
}
/// Keeps cold observer registration alive until direct configuration publishes,
/// or an entire MULTI queue executes, aborts, is discarded or is dropped.
pub(crate) struct Registration(Arc<Hub>);
impl Drop for Registration {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.preparations -= 1;
        self.0.update_enabled(&mut state);
    }
}
impl Hub {
    pub(crate) fn ensure(self: &Arc<Self>, db: &impl Engine) -> io::Result<Registration> {
        {
            let mut state = self.state.lock().unwrap();
            if state.observer.is_some() {
                state.preparations += 1;
                return Ok(Registration(self.clone()));
            }
        }
        let _guard = self.initialize.lock().unwrap();
        {
            let mut state = self.state.lock().unwrap();
            if state.observer.is_some() {
                state.preparations += 1;
                return Ok(Registration(self.clone()));
            }
        }
        let hub = Arc::downgrade(self);
        let observer: Arc<KeyObserver> = Arc::new(move |key, _kind: KeyPublication| {
            if let Some(hub) = hub.upgrade() {
                hub.observed(key);
            }
        });
        // Registration acquires storage guards, whose callbacks acquire state.
        // Never hold state across this call. Failed partial registration leaves
        // only expired weak subscriptions in the already visited shards.
        db.observe_keys(&observer)?;
        let mut state = self.state.lock().unwrap();
        state.observer = Some(observer);
        state.preparations += 1;
        self.registered.store(true, Ordering::Release);
        Ok(Registration(self.clone()))
    }
    #[inline(always)]
    pub(crate) fn enter(self: &Arc<Self>, record: &Arc<Record>, transaction: bool) -> Scope {
        let active = self.enabled.load(Ordering::Acquire)
            || transaction && self.registered.load(Ordering::Acquire);
        if !active {
            return Scope {
                previous: ManuallyDrop::new(None),
                origin: Origin::default(),
                active,
            };
        }
        self.enter_active(record)
    }
    #[inline(never)]
    fn enter_active(self: &Arc<Self>, record: &Arc<Record>) -> Scope {
        let previous = CURRENT.replace(Some(Changes {
            hub: self.clone(),
            record: record.clone(),
            broadcast: Broadcast::new(),
            atomic: None,
        }));
        let origin = ORIGIN.replace(Origin {
            first: record.id,
            last: record.id,
        });
        Scope {
            previous: ManuallyDrop::new(previous),
            origin,
            active: true,
        }
    }
    fn observed(self: &Arc<Self>, physical: &[u8]) {
        if IGNORE.get() != 0 {
            return;
        }
        let Some(key) = logical(physical) else { return };
        let origin = ORIGIN.get();
        let captured = CURRENT.with_borrow_mut(|current| {
            if let Some(c) = current
                && Arc::ptr_eq(&c.hub, self)
            {
                if let Some(log) = &mut c.atomic {
                    log.physical.push((Arc::from(key), origin));
                } else if self.enabled.load(Ordering::Acquire) {
                    self.invalidate(key, origin, &mut c.broadcast);
                }
                return true;
            }
            false
        });
        if !captured && self.enabled.load(Ordering::Acquire) {
            let mut broadcast = Broadcast::new();
            self.invalidate(key, origin, &mut broadcast);
            self.broadcast(broadcast);
        }
    }
    fn current_client(&self, id: i64) -> Option<Client> {
        let staged = CURRENT.with_borrow(|current| {
            current
                .as_ref()
                .filter(|c| std::ptr::eq(c.hub.as_ref(), self) && c.record.id == id)
                .and_then(|c| c.atomic.as_ref().map(|log| log.client.clone()))
        });
        staged.unwrap_or_else(|| self.state.lock().unwrap().clients.get(&id).cloned())
    }
    fn configure(&self, record: &Arc<Record>, next: Option<Client>) {
        let staged = CURRENT.with_borrow_mut(|current| {
            if let Some(c) = current
                && std::ptr::eq(c.hub.as_ref(), self)
                && c.record.id == record.id
                && let Some(log) = &mut c.atomic
            {
                log.client = next.clone();
                log.events.push(Event::Configure(next.clone()));
                return true;
            }
            false
        });
        if !staged {
            let mut state = self.state.lock().unwrap();
            record.tracking.store(next.is_some(), Ordering::Release);
            state.configure(record.id, next);
            self.update_enabled(&mut state);
        }
    }
    fn update_enabled(&self, state: &mut State) {
        let enabled = !state.clients.is_empty() || !state.keys.is_empty();
        self.enabled.store(enabled, Ordering::Release);
        if !enabled && state.preparations == 0 {
            self.registered.store(false, Ordering::Release);
            state.observer = None;
            // Keep serial: an older Scope may still own a broadcast batch.
            // Its prefix generation must never match a later registration.
        }
    }
    fn begin_read(self: &Arc<Self>, client: i64, keys: Vec<Key>) -> Read {
        let mut state = self.state.lock().unwrap();
        if !state.clients.get(&client).is_some_and(Client::remembers) {
            return Read::new(Reading::None);
        }
        let ticket = state.serial();
        for key in &keys {
            state
                .keys
                .entry(key.clone())
                .or_default()
                .pending
                .insert(client, (ticket, true));
        }
        Read::new(Reading::Pending {
            hub: self.clone(),
            client,
            ticket,
            keys,
        })
    }
    fn end_read(&self, client: i64, ticket: u64, keys: Vec<Key>, success: bool) {
        let mut output = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            let remember = success && state.clients.get(&client).is_some_and(Client::remembers);
            for key in keys {
                let Some(slot) = state.keys.get_mut(&key) else {
                    continue;
                };
                if let Some(&(id, valid)) = slot.pending.get(&client)
                    && id == ticket
                {
                    slot.pending.remove(&client);
                    if remember && valid {
                        slot.clients.insert(client);
                    }
                }
                if slot.empty() {
                    state.keys.remove(&key);
                }
            }
            self.evict(&mut state, &mut output);
            self.update_enabled(&mut state);
        }
        deliver(output);
    }
    fn evict(&self, state: &mut State, output: &mut Vec<Delivery>) {
        let limit = self.max_keys.load(Ordering::Relaxed);
        while limit != 0 && state.keys.len() > limit {
            let Some(key) = state
                .keys
                .iter()
                .find(|(_, slot)| slot.pending.is_empty())
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            Self::ordinary(
                state,
                &key,
                Origin::default(),
                None,
                &mut Vec::new(),
                output,
            );
        }
    }
    pub(crate) fn complete(&self, client: i64, client_command: bool, in_multi: bool) {
        if !client_command
            && !in_multi
            && self.enabled.load(Ordering::Relaxed)
            && let Some(client) = self.state.lock().unwrap().clients.get_mut(&client)
        {
            client.caching = false;
        }
    }
    pub(crate) fn disable(&self, client: i64) {
        let mut state = self.state.lock().unwrap();
        state.configure(client, None);
        self.update_enabled(&mut state);
    }
    pub(crate) fn limit(&self) -> usize {
        self.max_keys.load(Ordering::Relaxed)
    }
    pub(crate) fn set_limit(&self, max: usize) {
        self.max_keys.store(max, Ordering::Relaxed);
    }
    fn ordinary(
        state: &mut State,
        key: &[u8],
        origin: Origin,
        deferred: Option<i64>,
        pending: &mut Vec<Option<Key>>,
        output: &mut Vec<Delivery>,
    ) {
        let Some(slot) = state.keys.get_mut(key) else {
            return;
        };
        let mut clients = std::mem::take(&mut slot.clients);
        for (&id, (_, valid)) in &mut slot.pending {
            // The value being read comes after this command's lazy expiry.
            // Other writers must invalidate even a first, unfinished read.
            if id != origin.first && *valid {
                clients.insert(id);
                *valid = false;
            }
        }
        if slot.empty() {
            state.keys.remove(key);
        }
        for id in clients {
            let Some(client) = state.clients.get_mut(&id) else {
                continue;
            };
            if client.bcast || client.noloop && id == origin.first {
                continue;
            }
            if deferred == Some(id) {
                pending.push(Some(Arc::from(key)));
            } else {
                emit(client, Some(&[key]), output);
            }
        }
    }
    fn collect_broadcast(state: &State, key: &[u8], writer: i64, broadcast: &mut Broadcast) {
        let mut bound = key;
        while let Some((prefix, row)) = state
            .prefixes
            .range::<[u8], _>((Unbounded, Included(bound)))
            .next_back()
        {
            if bound.starts_with(prefix) {
                broadcast
                    .entry((prefix.clone(), row.generation))
                    .or_default()
                    .insert(Arc::from(key), writer);
                if prefix.is_empty() {
                    break;
                }
                bound = &prefix[..prefix.len() - 1];
            } else {
                let shared = bound
                    .iter()
                    .zip(prefix.iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                bound = &bound[..shared];
            }
        }
    }
    fn invalidate(&self, key: &[u8], origin: Origin, broadcast: &mut Broadcast) {
        let mut output = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            Self::ordinary(&mut state, key, origin, None, &mut Vec::new(), &mut output);
            Self::collect_broadcast(&state, key, origin.last, broadcast);
            self.update_enabled(&mut state);
        }
        deliver(output);
    }
    fn replay(&self, record: &Arc<Record>, log: Log, broadcast: &mut Broadcast) {
        let mut output = Vec::new();
        let mut pending = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            let writes: BTreeSet<_> = log
                .events
                .iter()
                .filter_map(|e| {
                    if let Event::Write(key, _) | Event::Ignored(key) = e {
                        Some(key.clone())
                    } else {
                        None
                    }
                })
                .collect();
            let flushed = log.events.iter().any(|e| matches!(e, Event::Flush));
            // Native-only expiry precedes the completed logical reads. Explicit
            // staged edits are already represented in their original order.
            if !flushed {
                for (key, origin) in log.physical {
                    if !writes.contains(&key) {
                        Self::ordinary(
                            &mut state,
                            &key,
                            origin,
                            Some(record.id),
                            &mut pending,
                            &mut output,
                        );
                        Self::collect_broadcast(&state, &key, origin.last, broadcast);
                    }
                }
            }
            for event in log.events {
                match event {
                    Event::Read(keys) => {
                        if state.clients.get(&record.id).is_some_and(Client::remembers) {
                            for key in keys {
                                state.keys.entry(key).or_default().clients.insert(record.id);
                            }
                        }
                    }
                    Event::Write(key, origin) => {
                        Self::ordinary(
                            &mut state,
                            &key,
                            origin,
                            Some(record.id),
                            &mut pending,
                            &mut output,
                        );
                        Self::collect_broadcast(&state, &key, origin.last, broadcast);
                    }
                    Event::Configure(next) => state.configure(record.id, next),
                    Event::Ignored(_) => {}
                    Event::Flush => {
                        for (&id, client) in &mut state.clients {
                            if id == record.id {
                                pending.push(None);
                            } else {
                                emit(client, None, &mut output);
                            }
                        }
                        for slot in state.keys.values_mut() {
                            slot.clients.clear();
                            for (_, valid) in slot.pending.values_mut() {
                                *valid = false;
                            }
                        }
                        state.keys.retain(|_, slot| !slot.empty());
                    }
                }
            }
            record
                .tracking
                .store(state.clients.contains_key(&record.id), Ordering::Release);
            let mut disabled = Client {
                record: Arc::downgrade(record),
                ..Default::default()
            };
            let client = state.clients.get_mut(&record.id).unwrap_or(&mut disabled);
            for key in pending {
                if let Some(key) = key {
                    emit(client, Some(&[&key]), &mut output);
                } else {
                    emit(client, None, &mut output);
                }
            }
            self.evict(&mut state, &mut output);
            self.update_enabled(&mut state);
        }
        deliver(output);
    }
    fn broadcast(&self, broadcast: Broadcast) {
        if broadcast.is_empty() {
            return;
        }
        let mut output = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            for ((prefix, generation), keys) in broadcast {
                let Some(row) = state
                    .prefixes
                    .get(&prefix)
                    .filter(|row| row.generation == generation)
                else {
                    continue;
                };
                let clients: Vec<_> = row.clients.iter().copied().collect();
                for id in clients {
                    let Some(client) = state.clients.get_mut(&id) else {
                        continue;
                    };
                    let keys: Vec<_> = keys
                        .iter()
                        .filter_map(|(key, writer)| {
                            (!client.noloop || id != *writer).then_some(key.as_ref())
                        })
                        .collect();
                    if !keys.is_empty() {
                        emit(client, Some(&keys), &mut output);
                    }
                }
            }
        }
        deliver(output);
    }

    pub(crate) fn command(
        self: &Arc<Self>,
        db: &impl Engine,
        registry: &Registry,
        record: &Arc<Record>,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if !args.at(0).eq_ignore_ascii_case(b"CLIENT") {
            return Ok(false);
        }
        let Some(sub) = args.get(1) else {
            return Ok(false);
        };
        if sub.eq_ignore_ascii_case(b"TRACKING") {
            if args.len() < 3 {
                resp::wrong_arity(out, b"client|tracking");
                return Ok(true);
            }
            let parsed = self.options(registry, record.id, args);
            let options = match parsed {
                Ok(options) => options,
                Err(error) => {
                    out.extend_from_slice(b"-ERR ");
                    out.extend_from_slice(&error);
                    out.extend_from_slice(b"\r\n");
                    return Ok(true);
                }
            };
            if let Some(mut next) = options {
                let _registration = self.ensure(db)?;
                let _ = record.tracker.set(Arc::downgrade(self));
                next.record = Arc::downgrade(record);
                if let Some(previous) = self.current_client(record.id) {
                    next.caching = previous.caching;
                    if next.bcast {
                        next.prefixes.extend(previous.prefixes);
                    }
                }
                self.configure(record, Some(next));
            } else {
                self.configure(record, None);
            }
            out.extend_from_slice(resp::OK);
        } else if sub.eq_ignore_ascii_case(b"CACHING") {
            if args.len() != 3 {
                resp::wrong_arity(out, b"client|caching");
                return Ok(true);
            }
            let mut client = self.current_client(record.id);
            let error = match client.as_mut() {
                None => Some(
                    "-ERR CLIENT CACHING can be called only when the client is in tracking mode with OPTIN or OPTOUT mode enabled",
                ),
                Some(client) if args.at(2).eq_ignore_ascii_case(b"YES") => {
                    if client.mode == 1 {
                        client.caching = true;
                        None
                    } else {
                        Some(
                            "-ERR CLIENT CACHING YES is only valid when tracking is enabled in OPTIN mode.",
                        )
                    }
                }
                Some(client) if args.at(2).eq_ignore_ascii_case(b"NO") => {
                    if client.mode == 2 {
                        client.caching = true;
                        None
                    } else {
                        Some(
                            "-ERR CLIENT CACHING NO is only valid when tracking is enabled in OPTOUT mode.",
                        )
                    }
                }
                Some(_) => Some("-ERR syntax error"),
            };
            if let Some(error) = error {
                resp::error(out, error);
            } else {
                self.configure(record, client);
                out.extend_from_slice(resp::OK);
            }
        } else if sub.eq_ignore_ascii_case(b"GETREDIR") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"client|getredir");
            } else {
                resp::int(
                    out,
                    self.current_client(record.id).map_or(-1, |c| c.redirect),
                );
            }
        } else if sub.eq_ignore_ascii_case(b"TRACKINGINFO") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"client|trackinginfo");
            } else {
                let version = record.fields.lock().unwrap().protocol;
                self.info(record.id, version, out);
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn options(
        &self,
        registry: &Registry,
        id: i64,
        args: Args<'_>,
    ) -> Result<Option<Client>, Vec<u8>> {
        let mut next = Client::default();
        let mut prefixes = Vec::<Arc<[u8]>>::new();
        let mut optin = false;
        let mut optout = false;
        let mut i = 3;
        while i < args.len() {
            let raw = args.at(i);
            if raw.eq_ignore_ascii_case(b"REDIRECT") && i + 1 < args.len() {
                if next.redirect != 0 {
                    return Err(b"A client can only redirect to a single other client".to_vec());
                }
                i += 1;
                let redir = super::integer(args.at(i))
                    .ok_or_else(|| b"value is not an integer or out of range".to_vec())?;
                let target = registry
                    .clients
                    .lock()
                    .unwrap()
                    .get(&redir)
                    .and_then(Weak::upgrade)
                    .filter(|record| !record.closed.load(Ordering::Acquire))
                    .ok_or_else(|| b"The client ID you want redirect to does not exist".to_vec())?;
                next.redirect = redir;
                next.recipient = Arc::downgrade(&target);
            } else if raw.eq_ignore_ascii_case(b"BCAST") {
                next.bcast = true;
            } else if raw.eq_ignore_ascii_case(b"NOLOOP") {
                next.noloop = true;
            } else if raw.eq_ignore_ascii_case(b"OPTIN") {
                optin = true;
            } else if raw.eq_ignore_ascii_case(b"OPTOUT") {
                optout = true;
            } else if raw.eq_ignore_ascii_case(b"PREFIX") && i + 1 < args.len() {
                i += 1;
                prefixes.push(Arc::from(args.at(i)));
            } else {
                return Err(b"syntax error".to_vec());
            }
            i += 1;
        }
        if args.at(2).eq_ignore_ascii_case(b"OFF") {
            return Ok(None);
        }
        if !args.at(2).eq_ignore_ascii_case(b"ON") {
            return Err(b"syntax error".to_vec());
        }
        if !next.bcast && !prefixes.is_empty() {
            return Err(b"PREFIX option requires BCAST mode to be enabled".to_vec());
        }
        let previous = self.current_client(id);
        let old = previous.as_ref();
        if old.is_some_and(|old| old.bcast != next.bcast) {
            return Err(b"You can't switch BCAST mode on/off before disabling tracking for this client, and then re-enabling it with a different mode.".to_vec());
        }
        if next.bcast && (optin || optout) {
            return Err(b"OPTIN and OPTOUT are not compatible with BCAST".to_vec());
        }
        if optin && optout {
            return Err(b"You can't specify both OPTIN mode and OPTOUT mode".to_vec());
        }
        if old.is_some_and(|old| optin && old.mode == 2 || optout && old.mode == 1) {
            return Err(b"You can't switch OPTIN/OPTOUT mode before disabling tracking for this client, and then re-enabling it with a different mode.".to_vec());
        }
        if next.bcast {
            for (i, prefix) in prefixes.iter().enumerate() {
                if let Some(old) = old {
                    for previous in &old.prefixes {
                        if overlaps(prefix, previous) {
                            return Err(collision(prefix, previous, true));
                        }
                    }
                }
                for other in &prefixes[i + 1..] {
                    if overlaps(prefix, other) {
                        return Err(collision(prefix, other, false));
                    }
                }
            }
            if prefixes.is_empty() {
                prefixes.push(Arc::from([]));
            }
        }
        next.mode = if optin {
            1
        } else if optout {
            2
        } else {
            0
        };
        next.prefixes.extend(prefixes);
        Ok(Some(next))
    }
    fn info(&self, id: i64, version: RespVersion, out: &mut Vec<u8>) {
        let current = self.current_client(id);
        let client = current.as_ref();
        let mut flags = vec![if client.is_some() {
            b"on".as_slice()
        } else {
            b"off"
        }];
        if let Some(client) = client {
            if client.bcast {
                flags.push(b"bcast");
            }
            match client.mode {
                1 => {
                    flags.push(b"optin");
                    if client.caching {
                        flags.push(b"caching-yes");
                    }
                }
                2 => {
                    flags.push(b"optout");
                    if client.caching {
                        flags.push(b"caching-no");
                    }
                }
                _ => {}
            }
            if client.noloop {
                flags.push(b"noloop");
            }
            if client.broken {
                flags.push(b"broken_redirect");
            }
        }
        let resp3 = version == RespVersion::Resp3;
        header(
            out,
            if resp3 { b'%' } else { b'*' },
            if resp3 { 3 } else { 6 },
        );
        resp::bulk(out, Some(b"flags"));
        header(out, if resp3 { b'~' } else { b'*' }, flags.len());
        for flag in flags {
            resp::bulk(out, Some(flag));
        }
        resp::bulk(out, Some(b"redirect"));
        resp::int(out, client.map_or(-1, |c| c.redirect));
        resp::bulk(out, Some(b"prefixes"));
        header(out, b'*', client.map_or(0, |c| c.prefixes.len()));
        if let Some(client) = client {
            for prefix in &client.prefixes {
                resp::bulk(out, Some(prefix));
            }
        }
    }
}
fn overlaps(a: &[u8], b: &[u8]) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
fn collision(a: &[u8], b: &[u8], existing: bool) -> Vec<u8> {
    let mut error = b"Prefix '".to_vec();
    let mut string = |bytes: &[u8]| {
        error.extend(
            bytes
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| if b == b'\n' || b == b'\r' { b' ' } else { b }),
        )
    };
    string(a);
    error.extend_from_slice(if existing {
        b"' overlaps with an existing prefix '"
    } else {
        b"' overlaps with another provided prefix '"
    });
    error.extend(
        b.iter()
            .take_while(|&&b| b != 0)
            .map(|&b| if b == b'\n' || b == b'\r' { b' ' } else { b }),
    );
    error.extend_from_slice(b"'. Prefixes for a single client must not overlap.");
    error
}
fn header(out: &mut Vec<u8>, tag: u8, count: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], tag, count as i64));
}
struct Delivery {
    record: Arc<Record>,
    bytes: Vec<u8>,
}
fn emit(client: &mut Client, keys: Option<&[&[u8]]>, output: &mut Vec<Delivery>) {
    let Some(source) = client.record.upgrade() else {
        return;
    };
    if source.closed.load(Ordering::Acquire) {
        return;
    }
    let target = if client.redirect != 0 {
        match client
            .recipient
            .upgrade()
            .filter(|record| !record.closed.load(Ordering::Acquire))
        {
            Some(target) => target,
            None => {
                client.broken = true;
                if source.fields.lock().unwrap().protocol == RespVersion::Resp3 {
                    let mut bytes = b">2\r\n$21\r\ntracking-redir-broken\r\n".to_vec();
                    resp::int(&mut bytes, client.redirect);
                    output.push(Delivery {
                        record: source,
                        bytes,
                    });
                }
                return;
            }
        }
    } else {
        source
    };
    let fields = target.fields.lock().unwrap();
    let version = fields.protocol;
    let mut bytes = Vec::new();
    if version == RespVersion::Resp3 {
        bytes.extend_from_slice(b">2\r\n$10\r\ninvalidate\r\n");
    } else if client.redirect != 0
        && fields.subscriptions + fields.pattern_subscriptions + fields.shard_subscriptions != 0
    {
        bytes.extend_from_slice(b"*3\r\n$7\r\nmessage\r\n$20\r\n__redis__:invalidate\r\n");
    } else {
        return;
    }
    drop(fields);
    if let Some(keys) = keys {
        header(&mut bytes, b'*', keys.len());
        for key in keys {
            resp::bulk(&mut bytes, Some(key));
        }
    } else {
        bytes.extend_from_slice(resp::nil(version));
    }
    output.push(Delivery {
        record: target,
        bytes,
    });
}
fn deliver(deliveries: Vec<Delivery>) {
    for delivery in deliveries {
        delivery.record.push(delivery.bytes.into());
    }
}

#[derive(Default)]
pub(super) struct Queue {
    bytes: usize,
    frames: VecDeque<Arc<[u8]>>,
}
impl Record {
    pub(crate) fn tracking_description(&self) -> Option<(bool, bool, i64)> {
        self.tracker.get().and_then(Weak::upgrade).and_then(|hub| {
            hub.state
                .lock()
                .unwrap()
                .clients
                .get(&self.id)
                .map(|c| (c.bcast, c.broken, c.redirect))
        })
    }
    pub(crate) fn attach_tracking(&self, hub: &Arc<Hub>) {
        let _ = self.tracker.set(Arc::downgrade(hub));
    }
    pub(crate) fn tracking_scope(self: &Arc<Self>) -> Option<Scope> {
        self.tracker
            .get()
            .and_then(Weak::upgrade)
            .map(|hub| hub.enter(self, false))
    }
    pub(crate) fn forget_tracking(&self) {
        self.tracking.store(false, Ordering::Release);
        if let Some(hub) = self.tracker.get().and_then(Weak::upgrade) {
            hub.disable(self.id);
        }
    }
    pub(crate) fn complete_tracking(&self, client_command: bool, in_multi: bool) {
        // Only this connection's completed ordinary commands consume CACHING.
        // Atomic configuration publishes tracking before command completion.
        if client_command || in_multi || !self.tracking.load(Ordering::Relaxed) {
            return;
        }
        if let Some(hub) = self.tracker.get().and_then(Weak::upgrade) {
            hub.complete(self.id, client_command, in_multi);
        }
    }
    pub(super) fn push(&self, frame: Arc<[u8]>) {
        let mut queue = self.pushes.get_or_init(Mutex::default).lock().unwrap();
        if frame.len() > resp::MAX_FRAME.saturating_sub(queue.bytes) {
            queue.frames.clear();
            queue.bytes = 0;
            drop(queue);
            self.kill(-1);
            return;
        }
        let notify = queue.frames.is_empty();
        queue.bytes += frame.len();
        queue.frames.push_back(frame);
        drop(queue);
        if notify {
            self.wake();
        }
    }
    pub(crate) fn drain_pushes(&self, out: &mut Vec<u8>) -> bool {
        let Some(queue) = self.pushes.get() else {
            return false;
        };
        let mut queue = queue.lock().unwrap();
        while out.len() < crate::REPLY_BATCH {
            let Some(frame) = queue.frames.pop_front() else {
                return false;
            };
            queue.bytes -= frame.len();
            out.extend_from_slice(&frame);
        }
        !queue.frames.is_empty()
    }
}

#[cfg(test)]
mod completion_tests;
#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod scope_tests;

#[cfg(test)]
mod read_scope_tests;
