//! One owner per ring. Poll control sockets, receive TCP streams into a
//! provided buffer group and keep at most one outstanding send per peer.
use super::{
    RawSocket,
    buffers::{Buffers, GROUP},
};
use crate::native_io::{ERROR, HUP, READ, REGISTER_PRESSURE};
use io_uring::{IoUring, Probe, cqueue, opcode, squeue, types};
use std::{io, time::Duration};

const SEND: u64 = 1 << 63;
const RX: u64 = 1 << 62;
const STEP: u64 = 1 << 32;

#[derive(Default)]
struct Slot {
    desired: Option<(RawSocket, i16)>,
    token: u64,
    armed: bool,
    cancelling: bool,
    queued: bool,
    large_frame: bool,
    send_id: u64,
    tx: Option<Vec<u8>>,
}

pub(crate) struct Ring {
    driver: IoUring,
    buffers: Buffers,
    slots: Vec<Slot>,
    changes: Vec<usize>,
    pub(super) events: Vec<(usize, i16)>,
    inputs: Vec<(usize, u16, usize)>,
    outputs: Vec<(usize, i32)>,
    pub(crate) plain: bool,
}

fn cancel(driver: &IoUring, which: types::CancelBuilder) -> io::Result<()> {
    match driver.submitter().register_sync_cancel(None, which) {
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Ok(()),
        result => result,
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // Pending SQEs cannot be submitted again. A failed kernel fence must
        // not release memory to which the kernel could still have a pointer.
        if cancel(&self.driver, types::CancelBuilder::any().all()).is_ok() {
            if self.driver.submitter().unregister_buf_ring(GROUP).is_ok() {
                self.buffers.release();
            }
        } else {
            for slot in &mut self.slots {
                if let Some(tx) = slot.tx.take() {
                    std::mem::forget(tx);
                }
            }
        }
    }
}

impl Ring {
    pub(super) fn new(capacity: usize) -> io::Result<Self> {
        let depth = (2 * capacity).max(64).next_power_of_two().min(32768) as u32;
        let driver = IoUring::builder()
            .setup_single_issuer()
            .setup_coop_taskrun()
            .setup_taskrun_flag()
            .setup_defer_taskrun()
            .build(depth)
            .or_else(|_| IoUring::new(depth))?;
        let mut probe = Probe::new();
        driver.submitter().register_probe(&mut probe)?;
        if !driver.params().is_feature_ext_arg()
            || !driver.params().is_feature_nodrop()
            || ![
                opcode::PollAdd::CODE,
                opcode::AsyncCancel::CODE,
                opcode::Recv::CODE,
                opcode::Send::CODE,
            ]
            .into_iter()
            .all(|code| probe.is_supported(code))
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "missing io_uring socket capabilities",
            ));
        }
        let buffers = Buffers::new(&driver)?;
        let mut ring = Self {
            driver,
            buffers,
            slots: std::iter::repeat_with(Slot::default)
                .take(capacity)
                .collect(),
            changes: Vec::new(),
            events: Vec::with_capacity(capacity),
            inputs: Vec::new(),
            outputs: Vec::new(),
            plain: false,
        };
        ring.probe_receive()?;
        Ok(ring)
    }

    fn probe_receive(&mut self) -> io::Result<()> {
        use std::{
            io::Write,
            os::{fd::AsRawFd, unix::net::UnixStream},
        };
        let (rx, mut tx) = UnixStream::pair()?;
        tx.write_all(b"x")?;
        let request = opcode::RecvMulti::new(types::Fd(rx.as_raw_fd()), GROUP)
            .build()
            .user_data(RX);
        self.queue(&request)?;
        self.driver.submit_and_wait(1)?;
        let cqe = self
            .driver
            .completion()
            .next()
            .ok_or_else(|| io::Error::other("missing receive probe"))?;
        if cqe.result() != 1 || !cqueue::more(cqe.flags()) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "multishot recv unavailable",
            ));
        }
        let id = cqueue::buffer_select(cqe.flags())
            .ok_or_else(|| io::Error::other("missing buffer id"))?;
        self.buffers.consume(id, 1, |_| {});
        cancel(&self.driver, types::CancelBuilder::user_data(RX))?;
        Ok(())
    }

    pub(crate) fn change(&mut self, index: usize, desired: Option<(RawSocket, i16)>) {
        if self.slots.len() <= index {
            self.slots.resize_with(index + 1, Slot::default);
        }
        let s = &mut self.slots[index];
        if s.desired == desired {
            return;
        }
        if self.plain && s.desired.is_none() && desired.is_some() {
            self.buffers.provision(index.saturating_sub(1));
        }
        s.desired = desired;
        if !s.queued {
            s.queued = true;
            self.changes.push(index);
        }
    }

    pub(super) fn delete(&mut self, index: usize) -> io::Result<()> {
        let Some(s) = self.slots.get_mut(index) else {
            return Ok(());
        };
        if s.tx.is_some() {
            self.flush_submissions()?;
            let s = &mut self.slots[index];
            cancel(&self.driver, types::CancelBuilder::user_data(s.send_id))?;
            s.tx = None;
        }
        let s = &self.slots[index];
        if s.armed && !s.cancelling {
            let token = s.token;
            self.queue(&opcode::AsyncCancel::new(token).build())?;
        }
        let s = &mut self.slots[index];
        s.desired = None;
        s.large_frame = false;
        s.armed = false;
        s.cancelling = false;
        Ok(())
    }

    #[cfg(feature = "replication")]
    pub(super) fn handoff(&self, index: usize) -> io::Result<()> {
        let s = &self.slots[index];
        if s.armed && s.token & RX != 0 {
            cancel(&self.driver, types::CancelBuilder::user_data(s.token))?;
        }
        Ok(())
    }

    // Multi-buffer bulk streams would otherwise monopolize the shared pool.
    // Keep processing already posted receives until the terminal CQE. Only
    // then can a readiness notification drive a direct receive on this fd.
    pub(crate) fn use_large_reads(&mut self, index: usize) {
        let s = &mut self.slots[index];
        if !s.large_frame {
            s.large_frame = true;
            if !s.queued {
                s.queued = true;
                self.changes.push(index);
            }
        }
    }

    pub(crate) fn sending(&self, index: usize) -> bool {
        self.slots[index].tx.is_some()
    }

    pub(crate) fn send(&mut self, index: usize, fd: RawSocket, bytes: Vec<u8>) -> io::Result<()> {
        let s = &self.slots[index];
        assert!(s.tx.is_none() && !bytes.is_empty());
        let id = SEND | ((s.send_id + STEP) & (SEND - STEP)) | (index as u64 + 1);
        let op = opcode::Send::new(
            types::Fd(fd),
            bytes.as_ptr(),
            bytes.len().min(i32::MAX as usize) as u32,
        )
        .flags(libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
        .build()
        .user_data(id);
        self.queue(&op)?;
        self.slots[index].send_id = id;
        self.slots[index].tx = Some(bytes);
        // Dispatch a burst while the owner is still executing other peers.
        if self.driver.submission().len() >= 16 {
            self.flush_submissions()?;
        }
        Ok(())
    }

    pub(crate) fn inputs(&mut self, mut input: impl FnMut(usize, &[u8])) {
        for (i, bid, n) in self.inputs.drain(..) {
            self.buffers.consume(bid, n, |bytes| input(i, bytes));
        }
    }

    pub(crate) fn outputs(&mut self, mut output: impl FnMut(usize, Vec<u8>, io::Result<usize>)) {
        for (i, n) in self.outputs.drain(..) {
            let bytes = self.slots[i].tx.take().unwrap();
            output(
                i,
                bytes,
                if n < 0 {
                    Err(io::Error::from_raw_os_error(-n))
                } else {
                    Ok(n as usize)
                },
            );
        }
    }

    fn prepare(&mut self) -> io::Result<()> {
        let mut changes = std::mem::take(&mut self.changes);
        for i in changes.drain(..) {
            let s = &mut self.slots[i];
            s.queued = false;
            if s.armed {
                if !s.cancelling {
                    s.cancelling = true;
                    let token = s.token;
                    self.queue(&opcode::AsyncCancel::new(token).build())?;
                }
                continue;
            }
            let Some((fd, mask)) = s.desired else {
                continue;
            };
            if mask == 0 {
                continue;
            }
            let rx = !s.large_frame && self.plain && i >= 2 && mask == READ;
            s.token = ((s.token + STEP) & (RX - STEP)) | (i as u64 + 1) | if rx { RX } else { 0 };
            s.armed = true;
            let op = if rx {
                opcode::RecvMulti::new(types::Fd(fd), GROUP).build()
            } else {
                opcode::PollAdd::new(types::Fd(fd), mask as u32).build()
            };
            let token = s.token;
            self.queue(&op.user_data(token))?;
        }
        self.changes = changes;
        Ok(())
    }
    fn queue(&mut self, entry: &squeue::Entry) -> io::Result<()> {
        loop {
            // SAFETY: receives use the registered pool. For sends the
            // allocation remains exclusively owned until the matching CQE.
            if unsafe { self.driver.submission().push(entry) }.is_ok() {
                return Ok(());
            }
            match self.driver.submit() {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) => return Err(io::Error::other("ring submission made no progress")),
                result => {
                    result?;
                }
            }
        }
    }

    fn flush_submissions(&mut self) -> io::Result<()> {
        while !self.driver.submission().is_empty() {
            match self.driver.submit() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) => return Err(io::Error::other("ring submission made no progress")),
                result => {
                    result?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        self.prepare()?;
        let ms = if self.driver.completion().is_empty() {
            ms
        } else {
            0
        };
        let status = match ms {
            -1 => self.driver.submit_and_wait(1),
            0 => self.driver.submit(),
            ms => {
                let timeout = types::Timespec::from(Duration::from_millis(ms as u64));
                self.driver
                    .submitter()
                    .submit_with_args(1, &types::SubmitArgs::new().timespec(&timeout))
            }
        };
        self.flush_submissions()?;
        match status {
            Err(e) if e.raw_os_error() == Some(libc::ETIME) => {}
            result => {
                result?;
            }
        }
        self.events.clear();
        for cq in self.driver.completion() {
            let token = cq.user_data();
            let n = cq.result();
            if token == RX {
                continue;
            } // setup probe cancellation
            if token == 0 {
                if n < 0 && !matches!(-n, libc::ENOENT | libc::EALREADY) {
                    return Err(io::Error::from_raw_os_error(-n));
                }
                continue;
            }
            let i = (token as u32 - 1) as usize;
            let s = &mut self.slots[i];
            if token & SEND != 0 {
                if s.send_id == token && s.tx.is_some() {
                    self.outputs.push((i, n));
                    self.events.push((i, 0));
                }
                continue;
            }
            let current = s.armed && s.token == token;
            if let Some(id) = cqueue::buffer_select(cq.flags()) {
                if current && n > 0 {
                    self.inputs.push((i, id, n as usize));
                } else {
                    self.buffers.consume(id, 0, |_| {});
                }
            } else if token & RX != 0 && n > 0 {
                return Err(io::Error::other("missing receive buffer"));
            }
            if !current {
                continue;
            }
            if !cqueue::more(cq.flags()) {
                s.armed = false;
                s.cancelling = false;
                if !s.queued {
                    s.queued = true;
                    self.changes.push(i);
                }
            }
            if n < 0 {
                match -n {
                    libc::ECANCELED | libc::EINTR | libc::EAGAIN | libc::ENOBUFS => continue,
                    _ if token & RX != 0 => self.events.push((i, ERROR)),
                    _ => {
                        let error = io::Error::from_raw_os_error(-n);
                        if !crate::native_io::resource_pressure(&error) {
                            return Err(error);
                        }
                        s.desired = None;
                        self.events.push((i, REGISTER_PRESSURE));
                    }
                }
            } else if token & RX != 0 {
                self.events.push((i, if n == 0 { HUP } else { 0 }));
            } else {
                self.events.push((i, n as i16));
            }
        }
        Ok(self.events.len())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native_io/linux/ring.rs"]
mod tests;
