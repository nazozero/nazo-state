use super::*;
use compio_driver::BufferRef;
use compio_io::AsyncReadManaged;
use std::cell::RefCell;

const PREFIX: usize = 256;
thread_local! {
    // Only complete requests may return their scratch; one buffer per I/O owner.
    static SPARE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

pub(super) struct Reader {
    managed: bool,
    ring: bool,
    hold_test: bool,
    trace: bool,
    held: Option<BufferRef>,
    copied: u64,
    pooled: u64,
    busy: u64,
}

impl Reader {
    pub(super) fn new() -> Self {
        Self {
            managed: std::env::var_os("NAZO_COMPIO_MANAGED").is_some(),
            ring: Runtime::current().driver_type().is_iouring(),
            hold_test: std::env::var_os("NAZO_POOL_HOLD_TEST").is_some(),
            trace: std::env::var_os("NAZO_POOL_TRACE").is_some(),
            held: None, copied: 0, pooled: 0, busy: 0,
        }
    }

    fn append(&mut self, peer: &mut Connection<Stream>, bytes: &[u8]) {
        if peer.rx.capacity() == 0 {
            peer.rx = SPARE.with_borrow_mut(std::mem::take);
        }
        peer.rx.extend_from_slice(bytes);
        if self.trace { self.copied += bytes.len() as u64; }
    }

    pub(super) fn release(&self, peer: &mut Connection<Stream>) {
        if self.managed && peer.decoder.start == peer.rx.len() && peer.rx.capacity() != 0 {
            peer.decoder.consumed(0);
            peer.rx.clear();
            let mut returned = std::mem::take(&mut peer.rx);
            if returned.capacity() <= RECEIVE {
                SPARE.with_borrow_mut(|spare| {
                    if spare.capacity() < returned.capacity() { std::mem::swap(spare, &mut returned); }
                });
            }
        }
    }

    async fn prefix(&mut self, peer: &mut Connection<Stream>, size: usize) -> io::Result<usize> {
        let cap = size.min(PREFIX);
        let result = limited(peer.partial.map(|at| at + WAIT_LIMIT),
            (&peer.socket).read([0u8; PREFIX].slice(..cap))).await?;
        let n = result.0?;
        if n == 0 { peer.closing = true; } else {
            self.append(peer, &result.1.into_inner()[..n]);
        }
        Ok(n)
    }

    async fn pool(&mut self, peer: &mut Connection<Stream>, size: usize) -> io::Result<usize> {
        let read = limited(peer.partial.map(|at| at + WAIT_LIMIT),
            (&peer.socket).read_managed(size.min(RECEIVE))).await?;
        match read {
            Ok(Some(buf)) if !buf.is_empty() => {
                let n = buf.len();
                if n > size { return Err(io::Error::other("managed buffer exceeded requested range")); }
                self.append(peer, &buf);
                if self.trace { self.pooled += n as u64; }
                if self.hold_test && self.held.is_none() { self.held = Some(buf); }
                Ok(n)
            }
            Ok(_) => { peer.closing = true; Ok(0) }
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                if self.trace { self.busy += 1; }
                self.prefix(peer, size).await
            }
            Err(e) => Err(e),
        }
    }

    pub(super) async fn receive(&mut self, peer: &mut Connection<Stream>, size: usize) -> io::Result<bool> {
        if !self.managed { return recv(peer, size).await; }
        let result = if self.ring {
            self.pool(peer, size).await
        } else {
            // Fallback pools reserve at submission. Idle peers only own PREFIX bytes.
            let n = match self.prefix(peer, size).await {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(false),
                Err(e) => return Err(e),
            };
            if n == PREFIX && n < size {
                let available = native_io::bytes_available(&peer.socket).unwrap_or(0).min(size - n);
                if available > 0 {
                    match self.pool(peer, available).await {
                        Ok(extra) => return Ok(n + extra == size),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(false),
                        Err(_) => { peer.closing = true; return Ok(false); }
                    }
                }
            }
            Ok(n)
        };
        match result {
            Ok(n) => Ok(n == size),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(false),
            Err(e) => Err(e),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if self.trace {
            eprintln!("pool-read copied={} managed={} busy={}", self.copied, self.pooled, self.busy);
        }
    }
}
