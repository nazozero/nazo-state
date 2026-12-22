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
    ring.slots[1].token = DATA - (2_u64 << 32) + 2;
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

#[test]
#[ignore = "requires an io_uring-enabled Linux kernel"]
fn batch_preserves_buffers_eagain_and_concurrent_poll() -> io::Result<()> {
    use std::io::Read;

    let mut driver = Ring::new(4)?;
    let (watch, mut writer) = UnixStream::pair()?;
    driver.change(0, Some((watch.as_raw_fd(), libc::POLLIN)));
    assert_eq!(driver.wait(0)?, 0);
    writer.write_all(b"wake")?;

    let (socket, mut peer) = UnixStream::pair()?;
    socket.set_nonblocking(true)?;
    let (idle, _keep) = UnixStream::pair()?;
    idle.set_nonblocking(true)?;
    peer.write_all(b"payload")?;
    driver.receive(2, socket.as_raw_fd(), Vec::new(), 64)?;
    driver.receive(3, idle.as_raw_fd(), Vec::new(), 64)?;
    let received: Vec<_> = driver.complete()?.collect();
    assert_eq!(received[0].0, 2);
    assert_eq!(received[0].1, b"payload");
    assert_eq!(received[1].0, 3);
    assert_eq!(
        received[1].2.as_ref().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert!(received[1].1.is_empty());
    assert_eq!(driver.wait(1000)?, 1);
    assert_eq!(driver.events[0].0, 0);

    driver.send(2, socket.as_raw_fd(), vec![42; 2 << 20])?;
    let (_, bytes, result) = driver.complete()?.next().unwrap();
    let sent = result?;
    assert!(sent > 0 && sent < bytes.len());
    let mut actual = vec![0; sent];
    peer.read_exact(&mut actual)?;
    assert_eq!(actual, &bytes[..sent]);
    Ok(())
}
