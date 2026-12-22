//! Poll generations survive descriptor reuse. Socket transfers own their buffers
//! until completion and drain before the reactor can recycle a peer slot.
use super::RawSocket;
use crate::native_io::BATCH_SIZE as BATCH;
use io_uring::{IoUring, Probe, opcode, squeue, types};
use std::{io, time::Duration};

struct Slot {
    desired: Option<(RawSocket, i16)>,
    token: u64,
    armed: bool,
    queued: bool,
}

const DATA: u64 = 1 << 63;

struct Transfer {
    index: usize,
    buffer: Vec<u8>,
    result: Option<i32>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        // Only an unrecoverable driver failure or panic can leave an outstanding
        // SQE at shutdown. The kernel may still own this bounded allocation.
        if self.result.is_none() {
            std::mem::forget(std::mem::take(&mut self.buffer));
        }
    }
}

type Completion = (usize, Vec<u8>, io::Result<usize>);

pub(crate) struct Ring {
    transfers: Vec<Transfer>,
    deferred: Vec<io_uring::cqueue::Entry>,
    driver: IoUring,
    slots: Vec<Slot>,
    changes: Vec<usize>,
    pub(super) events: Vec<(usize, i16)>,
}

impl Ring {
    pub(super) fn new(capacity: usize) -> io::Result<Self> {
        // Each changed slot needs at most one cancellation and one new poll.
        let depth = (2 * capacity).max(BATCH).next_power_of_two() as u32;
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
            || !probe.is_supported(opcode::PollAdd::CODE)
            || !probe.is_supported(opcode::PollRemove::CODE)
            || !probe.is_supported(opcode::Recv::CODE)
            || !probe.is_supported(opcode::Send::CODE)
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "io_uring requires timed waits, no-drop completions, poll add/remove and recv/send",
            ));
        }
        Ok(Self {
            driver,
            transfers: Vec::new(),
            deferred: Vec::new(),
            slots: (0..capacity)
                .map(|i| Slot {
                    desired: None,
                    token: i as u64 + 1,
                    armed: false,
                    queued: false,
                })
                .collect(),
            changes: Vec::with_capacity(capacity),
            events: Vec::with_capacity(capacity),
        })
    }

    pub(super) fn change(&mut self, index: usize, desired: Option<(RawSocket, i16)>) {
        while self.slots.len() <= index {
            self.slots.push(Slot {
                desired: None,
                token: self.slots.len() as u64 + 1,
                armed: false,
                queued: false,
            });
        }
        let slot = &mut self.slots[index];
        slot.desired = desired;
        if !slot.queued {
            slot.queued = true;
            self.changes.push(index);
        }
    }

    fn queue(&mut self, entry: &squeue::Entry) -> io::Result<()> {
        loop {
            // SAFETY: poll entries have no user pointers. For transfers the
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

    // Never wait for a remote peer in the completion barrier. EAGAIN returns
    // ownership to the ordinary readiness loop, as with nonblocking TCP.
    pub(crate) fn receive(
        &mut self,
        index: usize,
        fd: RawSocket,
        mut bytes: Vec<u8>,
        size: usize,
    ) -> io::Result<()> {
        assert!(bytes.is_empty());
        bytes.reserve(size);
        let op = opcode::Recv::new(types::Fd(fd), bytes.as_mut_ptr(), size.try_into().unwrap())
            .flags(libc::MSG_DONTWAIT)
            .build();
        self.transfer(index, bytes, op)
    }

    pub(crate) fn send(&mut self, index: usize, fd: RawSocket, bytes: Vec<u8>) -> io::Result<()> {
        assert!(!bytes.is_empty());
        let op = opcode::Send::new(
            types::Fd(fd),
            bytes.as_ptr(),
            bytes.len().min(i32::MAX as usize) as u32,
        )
        .flags(libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
        .build();
        self.transfer(index, bytes, op)
    }

    fn transfer(&mut self, index: usize, bytes: Vec<u8>, op: squeue::Entry) -> io::Result<()> {
        let token = DATA | self.transfers.len() as u64;
        self.transfers.push(Transfer {
            index,
            buffer: bytes,
            result: None,
        });
        if let Err(error) = self.queue(&op.user_data(token)) {
            // queue can fail only before this entry is published.
            self.transfers.pop().unwrap().result = Some(-libc::ECANCELED);
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn complete(&mut self) -> io::Result<impl Iterator<Item = Completion> + '_> {
        let mut left = self.transfers.len();
        while left != 0 {
            match self.driver.submit_and_wait(1) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                status => {
                    status?;
                }
            }
            for cq in self.driver.completion() {
                let token = cq.user_data();
                if token & DATA == 0 {
                    self.deferred.push(cq);
                    continue;
                }
                let transfer = &mut self.transfers[(token ^ DATA) as usize];
                assert!(transfer.result.replace(cq.result()).is_none());
                left -= 1;
            }
        }
        Ok(self.transfers.drain(..).map(|mut t| {
            let result = t.result.unwrap();
            let n = if result < 0 {
                Err(io::Error::from_raw_os_error(-result))
            } else {
                Ok(result as usize)
            };
            let mut bytes = std::mem::take(&mut t.buffer);
            if bytes.is_empty() && result > 0 {
                assert!(result as usize <= bytes.capacity());
                // SAFETY: recv completed and initialized precisely this prefix.
                unsafe { bytes.set_len(result as usize) };
            }
            (t.index, bytes, n)
        }))
    }

    fn prepare(&mut self) -> io::Result<()> {
        let mut changes = std::mem::take(&mut self.changes);
        for index in changes.drain(..) {
            let slot = &mut self.slots[index];
            slot.queued = false;
            let remove = slot
                .armed
                .then(|| opcode::PollRemove::new(slot.token).build().user_data(0));
            slot.armed = false;
            let add = if let Some((fd, mask)) = slot.desired {
                // The lower word is index + 1, so generation zero is valid.
                // Cancelled polls are drained each turn, long before wrap.
                slot.token = (slot.token + (1_u64 << 32)) & !DATA;
                slot.armed = true;
                Some(
                    opcode::PollAdd::new(types::Fd(fd), mask as u32)
                        .build()
                        .user_data(slot.token),
                )
            } else {
                None
            };
            if let Some(remove) = remove {
                self.queue(&remove)?;
            }
            if let Some(add) = add {
                self.queue(&add)?;
            }
        }
        self.changes = changes;
        Ok(())
    }

    pub(super) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        self.prepare()?;
        let ms = if self.deferred.is_empty() { ms } else { 0 };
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
        // A signal may interrupt submission after only a prefix reached the
        // kernel. Consume the rest before a peer may close and recycle its fd.
        while !self.driver.submission().is_empty() {
            match self.driver.submit() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) => return Err(io::Error::other("ring submission made no progress")),
                result => {
                    result?;
                }
            }
        }
        match status {
            Err(e) if e.raw_os_error() == Some(libc::ETIME) => {}
            status => {
                status?;
            }
        }
        self.events.clear();
        for completion in self.deferred.drain(..).chain(self.driver.completion()) {
            let token = completion.user_data();
            let result = completion.result();
            if token == 0 {
                // A poll may have fired before its removal reached the kernel.
                if result < 0 && !matches!(-result, libc::ENOENT | libc::EALREADY) {
                    return Err(io::Error::from_raw_os_error(-result));
                }
                continue;
            }
            let index = (token as u32 - 1) as usize;
            let slot = &mut self.slots[index];
            if !slot.armed || token != slot.token {
                continue;
            }
            slot.armed = false;
            if result < 0 {
                let error = io::Error::from_raw_os_error(-result);
                if crate::native_io::resource_pressure(&error) {
                    slot.desired = None;
                    self.events
                        .push((index, crate::native_io::REGISTER_PRESSURE));
                    continue;
                }
                return Err(error);
            }
            slot.queued = true;
            self.changes.push(index);
            self.events.push((index, result as i16));
        }
        Ok(self.events.len())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native_io/linux/ring.rs"]
mod tests;
