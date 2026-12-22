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
    ring.slots[1].token = RX - (2_u64 << 32) + 2;
    let (old, mut old_peer) = UnixStream::pair()?;
    let (new, mut new_peer) = UnixStream::pair()?;
    let (other, mut other_peer) = UnixStream::pair()?;
    ring.change(1, Some((old.as_raw_fd(), libc::POLLIN)));
    ring.change(2, Some((other.as_raw_fd(), libc::POLLIN)));
    assert_eq!(ring.wait(5)?, 0);
    // Force a stale completion to race removal and slot reuse.
    old_peer.write_all(b"x")?;
    ring.delete(1)?;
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
fn multishot_replenishes_and_orders_partial_sends() -> io::Result<()> {
    use std::io::Read;
    let mut ring = Ring::new(4)?;
    ring.plain = true;
    let (socket, mut peer) = UnixStream::pair()?;
    socket.set_nonblocking(true)?;
    let fd = socket.as_raw_fd();
    ring.change(2, Some((fd, READ)));
    let payload = vec![42; 160 * 1024];
    let writer = std::thread::spawn(move || {
        peer.write_all(&payload).unwrap();
        peer
    });
    let mut bytes = Vec::new();
    for _ in 0..100 {
        ring.wait(100)?;
        ring.inputs(|i, b| {
            assert_eq!(i, 2);
            bytes.extend_from_slice(b);
        });
        if bytes.len() == 160 * 1024 {
            break;
        }
    }
    assert_eq!(bytes, vec![42; 160 * 1024]);
    let mut peer = writer.join().unwrap();
    ring.send(2, fd, vec![9; 2 << 20])?;
    assert!(ring.sending(2));
    let mut sent = 0;
    for _ in 0..10 {
        ring.wait(100)?;
        ring.outputs(|i, b, r| {
            assert_eq!(i, 2);
            sent = r.unwrap();
            assert!(sent > 0 && sent < b.len());
        });
        if !ring.sending(2) {
            break;
        }
    }
    assert!(sent > 0);
    let mut out = vec![0; sent];
    peer.read_exact(&mut out)?;
    assert_eq!(out, vec![9; sent]);
    ring.delete(2)?;
    Ok(())
}

#[test]
#[ignore = "requires an io_uring-enabled Linux kernel"]
fn cancelled_receive_cannot_feed_reused_peer() -> io::Result<()> {
    let mut ring = Ring::new(4)?;
    ring.plain = true;
    let (old, mut first) = UnixStream::pair()?;
    let (new, mut second) = UnixStream::pair()?;
    ring.change(2, Some((old.as_raw_fd(), READ)));
    ring.wait(0)?;
    first.write_all(b"stale")?;
    ring.delete(2)?;
    ring.change(2, Some((new.as_raw_fd(), READ)));
    second.write_all(b"next")?;
    let mut data = Vec::new();
    for _ in 0..10 {
        ring.wait(100)?;
        ring.inputs(|_, b| data.extend_from_slice(b));
        if !data.is_empty() {
            break;
        }
    }
    assert_eq!(data, b"next");
    Ok(())
}

#[test]
#[ignore = "requires an io_uring-enabled Linux kernel"]
fn large_reads_wait_for_receive_cancellation() -> io::Result<()> {
    use std::io::Read;
    let mut ring = Ring::new(4)?;
    ring.plain = true;
    let (mut socket, mut peer) = UnixStream::pair()?;
    socket.set_nonblocking(true)?;
    ring.change(2, Some((socket.as_raw_fd(), READ)));
    ring.wait(0)?;
    ring.use_large_reads(2);
    let mut bytes = Vec::new();
    peer.write_all(b"first")?;
    for _ in 0..8 {
        ring.wait(20)?;
        ring.inputs(|_, b| bytes.extend_from_slice(b));
        if ring.slots[2].armed && ring.slots[2].token & RX == 0 {
            break;
        }
    }
    peer.write_all(b"second")?;
    for _ in 0..8 {
        ring.wait(20)?;
        if ring.events.iter().any(|&(i, m)| i == 2 && m & READ != 0) {
            let mut suffix = [0; 11];
            let n = socket.read(&mut suffix)?;
            bytes.extend_from_slice(&suffix[..n]);
            if bytes.len() == 11 {
                break;
            }
        }
    }
    assert_eq!(bytes, b"firstsecond");
    Ok(())
}
