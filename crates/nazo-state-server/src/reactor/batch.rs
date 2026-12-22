//! Plain TCP batch boundaries. No connection is recycled while the kernel
//! owns an input or reply buffer. Single-ready turns use direct socket I/O.
use super::*;

type Peer<S> = Option<(Connection<S>, Option<admission::Permit>)>;

pub(super) fn receive<E: Engine, S: Channel>(
    poller: &mut Poller,
    running: &[usize],
    peers: &mut [Peer<S>],
    pending: &mut [i16],
    input: &mut Vec<u8>,
) -> io::Result<()>
where
    for<'a> &'a S: Write,
{
    let ring = poller.ring().unwrap();
    // Only fresh requests. TLS, continuations, pending acknowledgements
    // and fragmented frames retain the normal bounded receive path.
    for chunk in running.chunks(native_io::BATCH_SIZE) {
        for &index in chunk {
            let Some((peer, _)) = peers[index].as_mut() else {
                continue;
            };
            if pending[index] == READ
                && peer.rx.is_empty()
                && peer.tx.is_empty()
                && !peer.buffered
                && !peer.closing
                && !peer.wal_wait
                && !peer.coalescing
                && peer.session.wait.is_none()
                && !peer.session.ack_pending()
            {
                let buffer = if peer.rx.capacity() == 0 {
                    std::mem::take(input)
                } else {
                    std::mem::take(&mut peer.rx)
                };
                ring.receive(index, raw_socket(peer.socket.tcp()), buffer, RECEIVE)?;
            }
        }
        for (index, bytes, result) in ring.complete()? {
            let peer = &mut peers[index].as_mut().unwrap().0;
            peer.rx = bytes;
            match result {
                Ok(0) => pending[index] = native_io::HUP,
                Ok(n) => {
                    // Durable turns may drain additional available bytes.
                    peer.buffered = !E::MAY_BLOCK || n < RECEIVE;
                    pending[index] |= native_io::BATCH_SEND;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => pending[index] = native_io::ERROR,
            }
        }
    }

    Ok(())
}

pub(super) fn send<S: Channel>(
    poller: &mut Poller,
    sends: &[usize],
    peers: &mut [Peer<S>],
    mut ready: impl FnMut(usize, i16),
) -> io::Result<()>
where
    for<'a> &'a S: Write,
{
    for chunk in sends.chunks(native_io::BATCH_SIZE) {
        let ring = poller.ring().unwrap();
        for &index in chunk {
            let peer = &mut peers[index].as_mut().unwrap().0;
            ring.send(
                index,
                raw_socket(peer.socket.tcp()),
                std::mem::take(&mut peer.tx),
            )?;
        }
        for (index, bytes, result) in ring.complete()? {
            let peer = &mut peers[index].as_mut().unwrap().0;
            peer.tx = bytes;
            if peer.finish_send(result).is_err() {
                ready(index, native_io::ERROR);
            } else if peer.ready_work() {
                ready(index, 0);
            }
        }
        for &index in chunk {
            let peer = &peers[index].as_ref().unwrap().0;
            if peer.interests() != READ {
                poller.modify(raw_socket(peer.socket.tcp()), index, peer.interests())?;
            }
        }
    }

    Ok(())
}
