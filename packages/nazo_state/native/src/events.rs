//! Keep pending messages and key generations in the core. A readiness pulse
//! carries only a subscription ID across the FFI boundary.
use super::{Reply, Store, commands::number};
use nazo_state::{
    DatabaseId, KeyWatch, Keyspace,
    pubsub::{PubSub, Subscription},
};
use std::{collections::HashMap, io, sync::Arc, time::Instant};

pub(super) struct Events {
    broker: PubSub,
    sources: HashMap<i64, Source>,
    ready: extern "C" fn(i64),
}

enum Source {
    Channel(Subscription),
    Key {
        key: Vec<u8>,
        token: KeyWatch,
        values: bool,
        signal: Arc<dyn Fn() + Send + Sync>,
    },
}

fn remaining_micros(token: &KeyWatch) -> i64 {
    token.deadline().map_or(-1, |at| {
        i64::try_from(at.saturating_duration_since(Instant::now()).as_micros()).unwrap_or(i64::MAX)
    })
}

impl Store {
    fn token(&self, key: &[u8]) -> io::Result<KeyWatch> {
        DatabaseId(0).with_key(key, |physical| {
            let mut tokens = with_store!(self, db => db.backend().watch_keys(&[physical]))?;
            Ok(tokens.pop().unwrap())
        })
    }

    fn snapshot(&self, key: &[u8], token: &KeyWatch, values: bool) -> io::Result<Reply> {
        let value = if values {
            with_store!(self, db => Keyspace::select(db.backend(), 0).get(key))?
        } else {
            None
        };
        Ok(Reply::List(vec![
            value.map_or(Reply::Null, Reply::Bytes),
            Reply::Int(remaining_micros(token)),
        ]))
    }
}

impl Events {
    pub(super) fn new(ready: extern "C" fn(i64)) -> Self {
        Self {
            broker: PubSub::default(),
            sources: HashMap::new(),
            ready,
        }
    }

    pub(super) fn invoke(&mut self, db: &Store, method: &str, args: &[&[u8]]) -> io::Result<Reply> {
        let ready = self.ready;
        match (method, args) {
            ("_publish", [channel, data]) => {
                Ok(Reply::Int(self.broker.publish(channel, data) as i64))
            }
            ("_subscribe", [id, channel]) => {
                let id = number(id)?;
                let mut sub = self.broker.subscriber(1 << 20, move || ready(id));
                sub.subscribe(channel);
                self.sources.insert(id, Source::Channel(sub));
                Ok(Reply::Null)
            }
            ("_watch" | "_changes", [id, key]) => {
                let values = method == "_watch";
                let id = number(id)?;
                let signal: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ready(id));
                let token = db.token(key)?;
                let first = db.snapshot(key, &token, values)?;
                token.wake_on_change(&signal);
                self.sources.insert(
                    id,
                    Source::Key {
                        key: key.to_vec(),
                        token,
                        signal,
                        values,
                    },
                );
                Ok(first)
            }
            ("_next", [id]) => {
                let id: i64 = number(id)?;
                match self.sources.get_mut(&id) {
                    Some(Source::Channel(sub)) => Ok(sub
                        .try_recv()?
                        .map_or(Reply::Null, |msg| Reply::Bytes(msg.payload.to_vec()))),
                    Some(Source::Key {
                        key,
                        token,
                        signal,
                        values,
                    }) => {
                        if token.unchanged_at(Instant::now()) {
                            return Ok(Reply::Int(remaining_micros(token)));
                        }
                        *token = db.token(key)?;
                        let snapshot = db.snapshot(key, token, *values)?;
                        token.wake_on_change(signal);
                        Ok(snapshot)
                    }
                    None => Ok(Reply::Null),
                }
            }
            ("_cancel", [id]) => {
                self.sources.remove(&number::<i64>(id)?);
                Ok(Reply::Null)
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}
