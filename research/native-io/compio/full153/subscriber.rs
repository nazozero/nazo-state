//! Keep one non-consuming socket observation alive while broker pushes are sent.
use super::*;
use std::pin::Pin;
use std::task::Poll;

type Peek = Pin<Box<dyn Future<Output = io::Result<usize>>>>;

pub(super) struct Incoming(Option<Peek>);

impl Incoming {
    pub(super) fn new() -> Self { Self(None) }

    pub(super) async fn readable(
        &mut self, socket: &Stream, wake: &flume::Receiver<()>, deadline: Option<Instant>,
    ) -> io::Result<bool> {
        let peek = self.0.get_or_insert_with(|| {
            // Cloning the Compio handle retains the same registered socket.
            let stream = socket.clone();
            Box::pin(async move { stream.peek([0u8; 1]).await.0 })
        });
        let mut signal = std::pin::pin!(wake.recv_async());
        let event = limited(deadline, std::future::poll_fn(|cx| {
            if let Poll::Ready(r) = peek.as_mut().poll(cx) {
                return Poll::Ready(Some(r));
            }
            match signal.as_mut().poll(cx) {
                Poll::Ready(_) => Poll::Ready(None),
                Poll::Pending => Poll::Pending,
            }
        })).await?;
        if let Some(r) = event {
            self.0 = None;
            match r {
                Ok(_) => Ok(true),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(false),
                Err(e) => Err(e),
            }
        } else {
            // The existing peek remains pending. Wake coalescing neither consumes
            // socket bytes nor re-submits an operation for every publication.
            Ok(false)
        }
    }
}
