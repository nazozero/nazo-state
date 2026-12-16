//! No user buffer is passed to the kernel. A poll token identifies one
//! registration, including across socket close and immediate slot/fd reuse.
use super::RawSocket;
use io_uring::{IoUring, Probe, opcode, squeue, types};
use std::{io, time::Duration};

struct Slot {
    desired: Option<(RawSocket, i16)>,
    token: u64,
    armed: bool,
    queued: bool,
}

pub(super) struct Ring {
    driver: IoUring,
    slots: Vec<Slot>,
    changes: Vec<usize>,
    pub(super) events: Vec<(usize, i16)>,
}

impl Ring {
    pub(super) fn new(capacity: usize) -> io::Result<Self> {
        // Each changed slot needs at most one cancellation and one new poll.
        let depth = (2 * capacity).next_power_of_two() as u32;
        let driver = IoUring::new(depth)?;
        let mut probe = Probe::new();
        driver.submitter().register_probe(&mut probe)?;
        if !driver.params().is_feature_ext_arg()
            || !driver.params().is_feature_nodrop()
            || !probe.is_supported(opcode::PollAdd::CODE)
            || !probe.is_supported(opcode::PollRemove::CODE)
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "ring needs timed waits, no-drop completions and poll add/remove",
            ));
        }
        Ok(Self {
            driver,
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
            // SAFETY: only pointer-free poll operations enter this queue. The
            // reactor retains each descriptor until its registration retires.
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
                slot.token = slot
                    .token
                    .checked_add(1_u64 << 32)
                    .ok_or_else(|| io::Error::other("exhausted poll tokens"))?;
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
        for completion in self.driver.completion() {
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
mod tests {
    use super::*;
    use std::{
        io::Write,
        os::{fd::AsRawFd, unix::net::UnixStream},
    };

    // Run explicitly on a ring-capable native kernel. Unsupported kernels
    // must report their setup error instead of silently passing as epoll.
    #[test]
    #[ignore = "requires an io_uring-enabled Linux kernel"]
    fn readiness_rearm_cancel_and_slot_reuse() -> io::Result<()> {
        let mut ring = Ring::new(3)?;
        let (old, mut old_peer) = UnixStream::pair()?;
        let (new, mut new_peer) = UnixStream::pair()?;
        let (other, mut other_peer) = UnixStream::pair()?;
        ring.change(1, Some((old.as_raw_fd(), libc::POLLIN)));
        ring.change(2, Some((other.as_raw_fd(), libc::POLLIN)));
        assert_eq!(ring.wait(5)?, 0);
        // Force a stale completion to race removal and slot reuse.
        old_peer.write_all(b"x")?;
        ring.change(1, None);
        drop(old);
        ring.change(1, Some((new.as_raw_fd(), libc::POLLIN)));
        other_peer.write_all(b"y")?;
        let mut saw_other = false;
        for _ in 0..4 {
            ring.wait(100)?;
            assert!(ring.events.iter().all(|&(slot, _)| slot == 2));
            if !ring.events.is_empty() {
                saw_other = true;
                break;
            }
        }
        assert!(saw_other);
        ring.change(2, None);
        new_peer.write_all(b"z")?;
        // An unread byte must be reported on each rearm (level semantics).
        for _ in 0..2 {
            let mut saw_new = false;
            for _ in 0..4 {
                ring.wait(100)?;
                assert!(
                    ring.events
                        .iter()
                        .all(|&(slot, mask)| slot == 1 && mask & libc::POLLIN != 0)
                );
                if !ring.events.is_empty() {
                    saw_new = true;
                    break;
                }
            }
            assert!(saw_new);
        }
        Ok(())
    }
}
