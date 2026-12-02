#!/usr/bin/env python3
"""Build controlled Sync-path arms. Applies to a disposable 726dd6b3 tree."""
from pathlib import Path

def replace(s, needle, value):
    assert s.count(needle)==1,needle
    return s.replace(needle,value)

p=Path("src/commit.rs")
s=p.read_text()
s=replace(s,"pub(crate) struct Committer {\n", '''#[derive(Clone, Copy, PartialEq, Eq)]
enum Study {
    Plain,
    Direct,
    Reuse,
}

impl Study {
    fn from_environment() -> Self {
        match std::env::var("NAZO_SYNC_PATH").as_deref() {
            Ok("direct") => Self::Direct,
            Ok("reuse") => Self::Reuse,
            _ => Self::Plain,
        }
    }
}

pub(crate) struct Committer {
    study: Study,
''')
s=replace(s,"            failed: AtomicBool::new(false),\n","            failed: AtomicBool::new(false),\n            study: Study::from_environment(),\n")
s=replace(s,"    pub(crate) fn append(&self, payload: Vec<u8>) -> io::Result<()> {","    pub(crate) fn append(&self, payload: &mut Vec<u8>) -> io::Result<()> {")
s=replace(s,"        state.pending.push(payload);",'''        // The immediately eligible caller owns this one frame until ACK. It
        // needn't allocate a queue entry if nobody earlier is already waiting.
        if self.study != Study::Plain
            && state.pending.is_empty()
            && let Some(journal) = state.journal.take()
        {
            state.next_ticket = ticket;
            drop(state);
            return self.write_batch(journal, std::iter::once(payload.as_slice()), ticket);
        }
        state.pending.push(std::mem::take(payload));''')
s=replace(s,'''                let mut leader = Leadership {
                    owner: self,
                    journal: Some(journal),
                };
                let result = leader
                    .journal
                    .as_mut()
                    .unwrap()
                    .append_batch(batch.iter().map(Vec::as_slice));
                // Release leadership after this batch, even if others queued
                // during sync. The caller can now publish and release its shards.
                return leader.finish(result, Some(completed));''','''                return self.write_batch(journal, batch.iter().map(Vec::as_slice), completed);''')
s=replace(s,'''    /// The caller holds every store shard, so no append may be active or queued.
''','''    fn write_batch<'a>(
        &self,
        journal: Journal,
        payloads: impl IntoIterator<Item = &'a [u8]>,
        completed: u64,
    ) -> io::Result<()> {
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
        };
        let result = leader.journal.as_mut().unwrap().append_batch(payloads);
        // Release leadership after this batch, even if others queued during
        // sync. The caller can now publish and release its shards.
        leader.finish(result, Some(completed))
    }

    pub(crate) fn reuse_frame_buffer(&self) -> bool {
        self.study == Study::Reuse
    }

    /// The caller holds every store shard, so no append may be active or queued.
''')
# Inherited test callsites still submit the exact same owned bytes.
s=s.replace(".append(", ".append(&mut ")
p.write_text(s)

p=Path("src/durable.rs")
s=p.read_text()
s=replace(s,"use std::borrow::Borrow;\n","use std::borrow::Borrow;\nuse std::cell::Cell;\n")
s=replace(s,'''        let bytes = postcard::to_stdvec(operations).map_err(codec_error)?;
        self.journal.append(bytes)''','''        if !self.journal.reuse_frame_buffer() {
            let mut bytes = postcard::to_stdvec(operations).map_err(codec_error)?;
            return self.journal.append(&mut bytes);
        }

        // No cache borrow spans user serialization or I/O. If this call must
        // enqueue, the committer takes its Vec and the cache gets nothing.
        let mut bytes = FRAME_BUFFER.try_with(Cell::take).unwrap_or_default();
        postcard::serialize_with_flavor(operations, AppendTo(&mut bytes)).map_err(codec_error)?;
        let result = self.journal.append(&mut bytes);
        if result.is_ok() && (1..=16 * 1024).contains(&bytes.capacity()) {
            bytes.clear();
            let _ = FRAME_BUFFER.try_with(|slot| slot.set(bytes));
        }
        result''')
s=replace(s,"fn codec_error(error: postcard::Error) -> io::Error {",'''thread_local! {
    static FRAME_BUFFER: Cell<Vec<u8>> = const { Cell::new(Vec::new()) };
}

// The stdvec flavor's direct push/extend operations, against retained storage.
struct AppendTo<'a>(&'a mut Vec<u8>);

impl postcard::ser_flavors::Flavor for AppendTo<'_> {
    type Output = ();

    #[inline(always)]
    fn try_push(&mut self, byte: u8) -> postcard::Result<()> {
        self.0.push(byte);
        Ok(())
    }

    #[inline(always)]
    fn try_extend(&mut self, bytes: &[u8]) -> postcard::Result<()> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn finalize(self) -> postcard::Result<()> {
        Ok(())
    }
}

fn codec_error(error: postcard::Error) -> io::Error {''')
s=s.replace("store.journal.append(vec![0])","store.journal.append(&mut vec![0])")
p.write_text(s)

