//! Return provided buffers before another wait. A peer with an in-flight
//! send accumulates input but cannot execute or send another reply.
use super::*;

type Peer<S> = Option<(Connection<S>, Option<admission::Permit>)>;

pub(super) fn collect<S: Channel>(
    poller: &mut Poller,
    peers: &mut [Peer<S>],
    pending: &mut [i16],
    input: &mut Vec<u8>,
) where
    for<'a> &'a S: Write,
{
    let ring = poller.ring().unwrap();
    ring.inputs(|i, bytes| {
        let peer = &mut peers[i].as_mut().unwrap().0;
        if peer.rx.capacity() == 0 {
            peer.rx = std::mem::take(input);
        }
        peer.append_received(bytes);
        if peer.rx.len() > resp::MAX_FRAME + RECEIVE * 8 {
            pending[i] |= native_io::ERROR;
        }
    });
    ring.outputs(|i, bytes, result| {
        let peer = &mut peers[i].as_mut().unwrap().0;
        peer.tx = bytes;
        if peer.finish_send(result).is_err() {
            pending[i] |= native_io::ERROR;
        }
    });
}
