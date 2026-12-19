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
