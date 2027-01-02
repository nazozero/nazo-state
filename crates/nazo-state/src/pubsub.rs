//! In-process channel and binary glob subscriptions, shared across databases.
use crate::ByteGlob;
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug)]
pub struct Message {
    /// Matched pattern, or `None` for a literal channel delivery.
    pub pattern: Option<Arc<[u8]>>,
    pub channel: Arc<[u8]>,
    pub payload: Arc<[u8]>,
}
impl Message {
    fn cost(&self) -> usize {
        self.channel.len()
            + self.payload.len()
            + self.pattern.as_ref().map_or(0, |p| p.len())
            + size_of::<Self>()
    }
}
#[derive(Default)]
struct Pending {
    messages: VecDeque<Message>,
    bytes: usize,
    closed: bool,
}
struct Inbox {
    pending: Mutex<Pending>,
    capacity: usize,
    notify: Box<dyn Fn() + Send + Sync>,
}
type PatternRoute = (ByteGlob, Vec<Arc<Inbox>>);
#[derive(Default)]
struct Routes {
    channels: HashMap<Arc<[u8]>, Vec<Arc<Inbox>>>,
    patterns: HashMap<Arc<[u8]>, PatternRoute>,
    deferred: Option<Deferred>,
}
#[derive(Default)]
struct Deferred {
    checkpoints: smallvec::SmallVec<[Option<usize>; 4]>,
    events: Vec<(Arc<Inbox>, Option<Message>)>,
    pending: HashMap<usize, (usize, bool)>,
}
#[derive(Default)]
struct Broker {
    gate: parking_lot::ReentrantMutex<()>,
    routes: Mutex<Routes>,
}
/// One broker per independently hosted service. Literal deliveries precede
/// pattern deliveries on each publication, sharing their channel and payload.
#[derive(Default, Clone)]
pub struct PubSub(Arc<Broker>);

/// Delay publications until a surrounding atomic data operation commits.
/// Membership operations remain available to this thread while other publishers
/// and membership changes wait. Dropping an uncommitted batch discards its
/// messages; the caller owns any corresponding connection-state rollback.
pub struct PublicationBatch<'a> {
    broker: &'a Broker,
    gate: Option<parking_lot::ReentrantMutexGuard<'a, ()>>,
    slot: usize,
    committed: bool,
}
type Names = Vec<Arc<[u8]>>;

pub struct Subscription {
    broker: PubSub,
    inbox: Arc<Inbox>,
    channels: Names,
    patterns: Names,
}
/// Emit the accepted message prefix before these acknowledgements, then later
/// publications through the memberships that remain. Both are captured under
/// the same lock as the atomic membership change.
pub struct Unsubscription {
    pub pending_messages: usize,
    pub acknowledgements: Vec<(Option<Arc<[u8]>>, usize)>,
}
impl PubSub {
    pub fn publication_batch(&self) -> PublicationBatch<'_> {
        let gate = self.0.gate.lock();
        let mut routes = self.0.routes.lock().unwrap();
        let pending = routes.deferred.get_or_insert_with(Default::default);
        let slot = pending
            .checkpoints
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                pending.checkpoints.push(None);
                pending.checkpoints.len() - 1
            });
        pending.checkpoints[slot] = Some(pending.events.len());
        PublicationBatch {
            broker: &self.0,
            gate: Some(gate),
            slot,
            committed: false,
        }
    }
    /// Notify on empty-to-ready transitions. Callbacks must be nonblocking.
    /// A slow receiver is disconnected when its byte budget fills.
    pub fn subscriber(
        &self,
        byte_budget: usize,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Subscription {
        Subscription {
            broker: self.clone(),
            inbox: Arc::new(Inbox {
                pending: Mutex::default(),
                capacity: byte_budget,
                notify: Box::new(notify),
            }),
            channels: Vec::new(),
            patterns: Vec::new(),
        }
    }
    pub fn publish(&self, channel: &[u8], payload: &[u8]) -> usize {
        let gate = self.0.gate.lock();
        let mut routes = self.0.routes.lock().unwrap();
        let Routes {
            channels,
            patterns,
            deferred,
        } = &mut *routes;
        let direct = channels.get_key_value(channel);
        if direct.is_none() && patterns.is_empty() {
            return 0;
        }
        // A nonmatching pattern publication need not copy the payload.
        let mut message: Option<Message> = None;
        let mut count = 0;
        let mut notifications = Vec::new();
        let mut deliver = |pattern: Option<&Arc<[u8]>>, receivers: &[Arc<Inbox>]| {
            let message = message.get_or_insert_with(|| Message {
                pattern: None,
                channel: direct.map_or_else(|| Arc::from(channel), |(name, _)| name.clone()),
                payload: Arc::from(payload),
            });
            message.pattern = pattern.cloned();
            for inbox in receivers {
                let accepted = if let Some(pending) = deferred.as_mut() {
                    pending.enqueue(inbox, message)
                } else {
                    enqueue(inbox, Some(message.clone()), &mut notifications)
                };
                count += usize::from(accepted);
            }
        };
        if let Some((_, receivers)) = direct {
            deliver(None, receivers);
        }
        for (name, (pattern, receivers)) in patterns.iter() {
            if pattern.matches_channel(channel) {
                deliver(Some(name), receivers);
            }
        }
        drop(routes);
        drop(gate);
        for inbox in notifications {
            (inbox.notify)();
        }
        count
    }
    /// Pattern subscriptions do not create an active literal channel.
    pub fn channels(&self, pattern: Option<&[u8]>) -> Vec<Arc<[u8]>> {
        let pattern = pattern.map(ByteGlob::channel);
        let _gate = self.0.gate.lock();
        self.0
            .routes
            .lock()
            .unwrap()
            .channels
            .keys()
            .filter(|name| pattern.as_ref().is_none_or(|p| p.matches_channel(name)))
            .cloned()
            .collect()
    }
    /// Preserve the input order and duplicate names in one snapshot.
    pub fn numsub(&self, names: &[&[u8]]) -> Vec<usize> {
        let _gate = self.0.gate.lock();
        let routes = self.0.routes.lock().unwrap();
        names
            .iter()
            .map(|name| routes.channels.get(*name).map_or(0, Vec::len))
            .collect()
    }
    /// Distinct patterns, independent of the number of their subscribers.
    pub fn numpat(&self) -> usize {
        let _gate = self.0.gate.lock();
        self.0.routes.lock().unwrap().patterns.len()
    }
}
impl Routes {
    fn add(&mut self, name: &[u8], inbox: &Arc<Inbox>, pattern: bool) -> Arc<[u8]> {
        if pattern {
            let name = self
                .patterns
                .get_key_value(name)
                .map_or_else(|| Arc::from(name), |(name, _)| name.clone());
            self.patterns
                .entry(name.clone())
                .or_insert_with(|| (ByteGlob::channel(&name), Vec::new()))
                .1
                .push(inbox.clone());
            name
        } else {
            let name = self
                .channels
                .get_key_value(name)
                .map_or_else(|| Arc::from(name), |(name, _)| name.clone());
            self.channels
                .entry(name.clone())
                .or_default()
                .push(inbox.clone());
            name
        }
    }
    fn remove(&mut self, name: &[u8], inbox: &Arc<Inbox>, pattern: bool) {
        if pattern {
            let (_, receivers) = self.patterns.get_mut(name).unwrap();
            receivers.retain(|v| !Arc::ptr_eq(v, inbox));
            if receivers.is_empty() {
                self.patterns.remove(name);
            }
        } else {
            let receivers = self.channels.get_mut(name).unwrap();
            receivers.retain(|v| !Arc::ptr_eq(v, inbox));
            if receivers.is_empty() {
                self.channels.remove(name);
            }
        }
    }
}

fn enqueue(
    inbox: &Arc<Inbox>,
    message: Option<Message>,
    notifications: &mut Vec<Arc<Inbox>>,
) -> bool {
    let mut pending = inbox.pending.lock().unwrap();
    if pending.closed {
        return false;
    }
    let notify = pending.messages.is_empty();
    let accepted = if let Some(message) = message
        && message.cost() <= inbox.capacity.saturating_sub(pending.bytes)
    {
        pending.bytes += message.cost();
        pending.messages.push_back(message);
        true
    } else {
        pending.closed = true;
        pending.messages.clear();
        pending.bytes = 0;
        false
    };
    drop(pending);
    if notify {
        notifications.push(inbox.clone());
    }
    accepted
}

impl Deferred {
    fn enqueue(&mut self, inbox: &Arc<Inbox>, message: &Message) -> bool {
        let p = inbox.pending.lock().unwrap();
        let (bytes, closed) = self.pending.entry(Arc::as_ptr(inbox) as usize).or_default();
        if p.closed || *closed {
            return false;
        }
        let cost = message.cost();
        let accepted = cost
            <= inbox
                .capacity
                .saturating_sub(p.bytes.saturating_add(*bytes));
        if accepted {
            *bytes += cost;
        } else {
            *closed = true;
        }
        self.events
            .push((inbox.clone(), accepted.then(|| message.clone())));
        accepted
    }
    fn truncate(&mut self, checkpoint: usize) -> Vec<(Arc<Inbox>, Option<Message>)> {
        if self.events.len() == checkpoint {
            return Vec::new();
        }
        // Guards can be dropped in any order. A rollback discarding a younger
        // batch's prefix must move its boundary before more publications arrive.
        for at in self.checkpoints.iter_mut().flatten() {
            *at = (*at).min(checkpoint);
        }
        self.pending.clear();
        if checkpoint == 0 {
            return std::mem::take(&mut self.events);
        }
        let discarded = self.events.split_off(checkpoint);
        for (inbox, message) in &self.events {
            let (bytes, closed) = self.pending.entry(Arc::as_ptr(inbox) as usize).or_default();
            if let Some(message) = message {
                *bytes += message.cost();
            } else {
                *closed = true;
            }
        }
        discarded
    }
}

impl PublicationBatch<'_> {
    pub fn commit(mut self) {
        self.committed = true;
    }
}
impl Drop for PublicationBatch<'_> {
    fn drop(&mut self) {
        let mut routes = self.broker.routes.lock().unwrap();
        let pending = routes.deferred.as_mut().expect("active publication batch");
        let checkpoint = pending.checkpoints[self.slot].take().unwrap();
        // The last inbox can own a callback whose captured subscriptions
        // reenter this broker on drop. Retain both event lists past unlock.
        let _discarded = (!self.committed).then(|| pending.truncate(checkpoint));
        let mut events = if pending.checkpoints.iter().all(Option::is_none) {
            routes.deferred.take().unwrap().events
        } else {
            Vec::new()
        };
        drop(routes);
        let mut notifications = Vec::new();
        for (inbox, message) in &mut events {
            enqueue(inbox, message.take(), &mut notifications);
        }
        drop(self.gate.take());
        for inbox in notifications {
            (inbox.notify)();
        }
    }
}
fn select_members<'a>(
    channels: &'a mut Names,
    patterns: &'a mut Names,
    pattern: bool,
) -> (&'a mut Names, usize) {
    if pattern {
        (patterns, channels.len())
    } else {
        (channels, patterns.len())
    }
}

// Only a new membership needs to register a route. Single-name callers
// can leave the routing table unlocked when the name is already present.
fn add_member(names: &mut Names, name: &[u8], register: impl FnOnce() -> Arc<[u8]>) {
    if !names.iter().any(|s| &**s == name) {
        names.push(register());
    }
}

fn take_member(names: &mut Names, name: &[u8]) -> Option<Arc<[u8]>> {
    let index = names.iter().position(|s| &**s == name)?;
    Some(names.swap_remove(index))
}

impl Subscription {
    pub fn len(&self) -> usize {
        self.channels.len() + self.patterns.len()
    }
    pub fn is_empty(&self) -> bool {
        self.channels.is_empty() && self.patterns.is_empty()
    }
    pub fn subscribe(&mut self, channel: &[u8]) -> usize {
        self.add(channel, false)
    }
    pub fn psubscribe(&mut self, pattern: &[u8]) -> usize {
        self.add(pattern, true)
    }
    fn add(&mut self, name: &[u8], pattern: bool) -> usize {
        let _gate = self.broker.0.gate.lock();
        let (names, other) = select_members(&mut self.channels, &mut self.patterns, pattern);
        add_member(names, name, || {
            self.broker
                .0
                .routes
                .lock()
                .unwrap()
                .add(name, &self.inbox, pattern)
        });
        names.len() + other
    }
    /// One publication observes the complete old or new membership set.
    pub fn subscribe_many(&mut self, names: &[&[u8]], pattern: bool) -> Vec<usize> {
        let _gate = self.broker.0.gate.lock();
        let mut routes = self.broker.0.routes.lock().unwrap();
        let (members, other) = select_members(&mut self.channels, &mut self.patterns, pattern);
        names
            .iter()
            .map(|name| {
                add_member(members, name, || routes.add(name, &self.inbox, pattern));
                members.len() + other
            })
            .collect()
    }
    pub fn unsubscribe(&mut self, channel: &[u8]) -> usize {
        self.remove(channel, false)
    }
    pub fn punsubscribe(&mut self, pattern: &[u8]) -> usize {
        self.remove(pattern, true)
    }
    fn remove(&mut self, name: &[u8], pattern: bool) -> usize {
        let _gate = self.broker.0.gate.lock();
        let (names, other) = select_members(&mut self.channels, &mut self.patterns, pattern);
        if let Some(name) = take_member(names, name) {
            self.broker
                .0
                .routes
                .lock()
                .unwrap()
                .remove(&name, &self.inbox, pattern);
        }
        names.len() + other
    }
    /// Empty names detach every membership of the chosen kind. Memberships of
    /// the other kind remain and contribute to all acknowledgement counts.
    pub fn unsubscribe_many(&mut self, names: &[&[u8]], pattern: bool) -> Unsubscription {
        let _gate = self.broker.0.gate.lock();
        let mut routes = self.broker.0.routes.lock().unwrap();
        let (members, other) = select_members(&mut self.channels, &mut self.patterns, pattern);
        let mut acknowledgements = Vec::with_capacity(if names.is_empty() {
            members.len().max(1)
        } else {
            names.len()
        });
        if names.is_empty() {
            if members.is_empty() {
                acknowledgements.push((None, other));
            }
            while let Some(name) = members.pop() {
                routes.remove(&name, &self.inbox, pattern);
                acknowledgements.push((Some(name), members.len() + other));
            }
        } else {
            for name in names {
                let name = if let Some(name) = take_member(members, name) {
                    routes.remove(&name, &self.inbox, pattern);
                    name
                } else {
                    Arc::from(*name)
                };
                acknowledgements.push((Some(name), members.len() + other));
            }
        }
        Unsubscription {
            pending_messages: self.inbox.pending.lock().unwrap().messages.len(),
            acknowledgements,
        }
    }
    /// Detach literal channels; accepted messages and pattern memberships stay.
    pub fn unsubscribe_all(&mut self) -> Vec<Arc<[u8]>> {
        self.remove_all(false)
    }
    pub fn punsubscribe_all(&mut self) -> Vec<Arc<[u8]>> {
        self.remove_all(true)
    }
    fn remove_all(&mut self, pattern: bool) -> Vec<Arc<[u8]>> {
        let _gate = self.broker.0.gate.lock();
        let (names, _) = select_members(&mut self.channels, &mut self.patterns, pattern);
        let names = std::mem::take(names);
        if !names.is_empty() {
            let mut routes = self.broker.0.routes.lock().unwrap();
            for name in &names {
                routes.remove(name, &self.inbox, pattern);
            }
        }
        names
    }
    pub fn pending_messages(&self) -> usize {
        self.inbox.pending.lock().unwrap().messages.len()
    }
    pub fn channels(&self) -> &[Arc<[u8]>] {
        &self.channels
    }
    pub fn patterns(&self) -> &[Arc<[u8]>] {
        &self.patterns
    }
    pub fn try_recv(&self) -> io::Result<Option<Message>> {
        let mut p = self.inbox.pending.lock().unwrap();
        if p.closed {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "subscriber exceeded its output limit",
            ));
        }
        let msg = p.messages.pop_front();
        if let Some(msg) = &msg {
            p.bytes -= msg.cost();
        }
        Ok(msg)
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _gate = self.broker.0.gate.lock();
        let mut routes = self.broker.0.routes.lock().unwrap();
        for name in &self.channels {
            routes.remove(name, &self.inbox, false);
        }
        for name in &self.patterns {
            routes.remove(name, &self.inbox, true);
        }
    }
}
