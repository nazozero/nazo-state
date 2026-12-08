//! In-process channel subscriptions. A broker is shared across logical databases.
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug)]
pub struct Message {
    pub channel: Arc<[u8]>,
    pub payload: Arc<[u8]>,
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

type Channels = HashMap<Arc<[u8]>, Vec<Arc<Inbox>>>;

/// Construct one broker per independently hosted service.
#[derive(Default, Clone)]
pub struct PubSub(Arc<Mutex<Channels>>);

pub struct Subscription {
    broker: PubSub,
    inbox: Arc<Inbox>,
    channels: Vec<Arc<[u8]>>,
}

impl PubSub {
    /// Notify the consumer on an empty-to-ready transition. Callbacks must be
    /// nonblocking. A slow receiver is disconnected when its byte budget fills.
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
        }
    }

    pub fn publish(&self, channel: &[u8], payload: &[u8]) -> usize {
        let channels = self.0.lock().unwrap();
        let Some((name, receivers)) = channels.get_key_value(channel) else {
            return 0;
        };
        let message = Message {
            channel: name.clone(),
            payload: Arc::from(payload),
        };
        let cost = name.len() + payload.len() + std::mem::size_of::<Message>();
        let mut count = 0;
        let mut notifications = Vec::new();
        for inbox in receivers {
            let mut p = inbox.pending.lock().unwrap();
            if p.closed {
                continue;
            }
            let notify = p.messages.is_empty();
            if cost > inbox.capacity.saturating_sub(p.bytes) {
                p.closed = true;
                p.messages.clear();
                p.bytes = 0;
            } else {
                count += 1;
                p.messages.push_back(message.clone());
                p.bytes += cost;
            }
            drop(p);
            if notify {
                notifications.push(inbox.clone());
            }
        }
        drop(channels);
        for inbox in notifications {
            (inbox.notify)();
        }
        count
    }
}

impl Subscription {
    pub fn subscribe(&mut self, channel: &[u8]) -> usize {
        if !self.channels.iter().any(|s| &**s == channel) {
            let mut broker = self.broker.0.lock().unwrap();
            let name = broker
                .get_key_value(channel)
                .map(|(s, _)| s.clone())
                .unwrap_or_else(|| Arc::from(channel));
            broker
                .entry(name.clone())
                .or_default()
                .push(self.inbox.clone());
            self.channels.push(name);
        }
        self.channels.len()
    }
    pub fn unsubscribe(&mut self, channel: &[u8]) -> usize {
        if let Some(i) = self.channels.iter().position(|s| &**s == channel) {
            let name = self.channels.swap_remove(i);
            self.unregister(&mut self.broker.0.lock().unwrap(), &name);
        }
        self.channels.len()
    }

    fn unregister(&self, broker: &mut Channels, name: &Arc<[u8]>) {
        let list = broker.get_mut(name).unwrap();
        list.retain(|v| !Arc::ptr_eq(v, &self.inbox));
        if list.is_empty() {
            broker.remove(name);
        }
    }

    /// Detach all memberships and transfer their names to the caller without
    /// duplicating them. Messages already published remain in the inbox.
    pub fn unsubscribe_all(&mut self) -> Vec<Arc<[u8]>> {
        let names = std::mem::take(&mut self.channels);
        if !names.is_empty() {
            let mut broker = self.broker.0.lock().unwrap();
            for name in &names {
                self.unregister(&mut broker, name);
            }
        }
        names
    }

    /// Number of accepted messages awaiting this subscriber's read.
    pub fn pending_messages(&self) -> usize {
        self.inbox.pending.lock().unwrap().messages.len()
    }

    pub fn channels(&self) -> &[Arc<[u8]>] {
        &self.channels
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
            p.bytes -= msg.channel.len() + msg.payload.len() + std::mem::size_of::<Message>();
        }
        Ok(msg)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.unsubscribe_all();
    }
}
