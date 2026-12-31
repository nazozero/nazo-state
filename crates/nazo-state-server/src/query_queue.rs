//! Shard queries own their arguments until the worker drops the task.
//! Each service keeps a separate queue and pending byte counter.
use crate::resp::{Args, MAX_FRAME};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub(crate) struct Queue<T>(std::sync::Mutex<Option<std::sync::mpsc::SyncSender<T>>>);

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self(std::sync::Mutex::new(None))
    }
}

impl<T: Send + 'static> Queue<T> {
    pub(crate) fn submit<F: Fn(T) + Clone + Send + 'static>(
        &self,
        task: T,
        name: &str,
        worker: impl FnOnce() -> F,
        rejection: impl FnOnce() -> std::io::Error,
    ) -> std::io::Result<()> {
        use std::sync::mpsc::TrySendError;
        let mut queue = self.0.lock().unwrap();
        let sender = match queue.as_ref() {
            Some(sender) => sender,
            None => {
                let run = worker();
                queue.insert(crate::admission::start_workers(name, 4, 64, move || run)?)
            }
        };
        match sender.try_send(task) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(rejection()),
            Err(TrySendError::Disconnected(_)) => {
                *queue = None;
                // Keep the service's RESP error text while distinguishing a dead pool.
                Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    rejection(),
                ))
            }
        }
    }
}

pub(crate) fn lock_reply<T>(reply: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    reply
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(any(
    test,
    feature = "timeseries",
    all(feature = "search", feature = "cluster")
))]
pub(crate) fn run_worker(
    run: impl FnOnce(),
    client: std::sync::Weak<crate::client::Record>,
    failed: impl FnOnce(),
) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
        failed();
        if let Some(client) = client.upgrade() {
            client.wake();
        }
    }
}

const MAX_PENDING_BYTES: usize = 2 * MAX_FRAME;

pub(crate) struct QueuedArgs {
    args: crate::resp::OwnedArgs,
    _reservation: Reservation,
}

struct Reservation {
    bytes: Arc<AtomicUsize>,
    size: usize,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.bytes.fetch_sub(self.size, Ordering::AcqRel);
    }
}

impl QueuedArgs {
    pub(crate) fn capture(args: Args<'_>, pending: &Arc<AtomicUsize>) -> Option<Self> {
        let size = args.payload_bytes();
        let reserved = args
            .len()
            .checked_mul(std::mem::size_of::<(usize, usize)>())?
            .checked_add(size)?;
        pending
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(reserved)
                    .filter(|&n| n <= MAX_PENDING_BYTES)
            })
            .ok()?;
        let reservation = Reservation {
            bytes: pending.clone(),
            size: reserved,
        };
        Some(Self {
            args: crate::resp::OwnedArgs::capture(args, size),
            _reservation: reservation,
        })
    }

    pub(crate) fn as_args(&self) -> Args<'_> {
        self.args.as_args()
    }
}

#[cfg(test)]
#[path = "../tests/unit/query_queue.rs"]
mod tests;
