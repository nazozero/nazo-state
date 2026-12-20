//! Shard queries own their arguments until the worker drops the task.
//! Each service keeps a separate queue and pending byte counter.
use crate::resp::{Args, MAX_FRAME};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const MAX_PENDING_BYTES: usize = 2 * MAX_FRAME;

pub(crate) struct QueuedArgs {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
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
        let size = args.tail(0).map(<[u8]>::len).sum::<usize>();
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
        let mut data = Vec::with_capacity(size);
        let spans = args
            .tail(0)
            .map(|part| {
                let start = data.len();
                data.extend_from_slice(part);
                (start, data.len())
            })
            .collect();
        Some(Self {
            data,
            spans,
            _reservation: reservation,
        })
    }

    pub(crate) fn as_args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}

#[cfg(test)]
#[path = "../tests/unit/query_queue.rs"]
mod tests;
