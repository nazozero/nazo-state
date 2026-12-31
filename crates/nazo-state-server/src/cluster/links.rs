use super::{RespVersion, State, array, resp};
use crate::Transport as TcpStream;
use std::{
    io::{self, Write},
    net::Shutdown,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
#[path = "../../tests/unit/cluster/links_tests.rs"]
mod tests;

// Only the bus worker owns the connection. Expired entries are reclaimed
// on the next registration, even if nobody ever runs CLUSTER LINKS.
#[derive(Default)]
pub(super) struct Links(Mutex<Vec<Weak<Link>>>);

pub(super) struct Link {
    pub(super) stream: TcpStream,
    inbound: bool,
    created: i64,
    node: String,
    sending: AtomicUsize,
}

impl Link {
    pub(super) fn new(stream: TcpStream, inbound: bool) -> Arc<Self> {
        Arc::new(Self {
            stream,
            inbound,
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64,
            node: String::new(),
            sending: AtomicUsize::new(0),
        })
    }

    pub(super) fn peer(&self) -> &str {
        &self.node
    }

    pub(super) fn send(&self, frame: &[u8]) -> io::Result<()> {
        // Synchronous transport has at most one frame in the send queue.
        self.sending.store(frame.len(), Ordering::Relaxed);
        let result = (&self.stream).write_all(frame);
        self.sending.store(0, Ordering::Relaxed);
        result
    }
}

impl Links {
    pub(super) fn associate(
        &self,
        state: &State,
        link: &mut Arc<Link>,
        sender: &[u8],
    ) -> io::Result<()> {
        let node = std::str::from_utf8(sender).map_err(io::Error::other)?;
        if !state.nodes.contains_key(node) {
            return Err(io::Error::other("cluster peer removed"));
        }
        Arc::get_mut(link).unwrap().node = node.to_owned();
        let mut links = self.0.lock().unwrap();
        links.retain(|entry| entry.strong_count() != 0);
        links.push(Arc::downgrade(link));
        Ok(())
    }

    pub(super) fn disconnect(&self, node: Option<&str>) {
        self.0.lock().unwrap().retain(|entry| {
            let Some(link) = entry.upgrade() else {
                return false;
            };
            if node.is_some_and(|id| id != link.node) {
                return true;
            }
            let _ = link.stream.shutdown(Shutdown::Both);
            false
        });
    }

    pub(super) fn reply(&self, state: &State, v: RespVersion, out: &mut Vec<u8>) {
        let links: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|link| state.nodes.contains_key(&link.node))
            .collect();
        array(out, links.len());
        for link in links {
            let sending = link.sending.load(Ordering::Relaxed);
            resp::map_header(out, 6, v);
            resp::bulk(out, Some(b"direction"));
            resp::bulk(out, Some(if link.inbound { b"from" } else { b"to" }));
            resp::bulk(out, Some(b"node"));
            resp::bulk(out, Some(link.node.as_bytes()));
            resp::bulk(out, Some(b"create-time"));
            resp::int(out, link.created);
            resp::bulk(out, Some(b"events"));
            resp::bulk(out, Some(if sending == 0 { b"r" } else { b"rw" }));
            resp::bulk(out, Some(b"send-buffer-allocated"));
            resp::int(out, sending as i64);
            resp::bulk(out, Some(b"send-buffer-used"));
            resp::int(out, sending as i64);
        }
    }
}
