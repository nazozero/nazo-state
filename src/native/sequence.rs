//! Both ordered sequences use the same transaction, recovery and retirement boundary.
//! The predecessor type selects the decoder. No positional patch can edit a stream.
use super::{SetView, list::pages as list, stream::pages as stream, wrong_type};
use std::io;

#[doc(hidden)]
pub enum SequenceEdit<'a, 'b> {
    Stream(&'a mut stream::StreamEdit<'b>),
    List(&'a mut list::Edit<'b>),
    Push(list::Push<'a>),
}
impl SequenceEdit<'_, '_> {
    pub(crate) fn promote(&self, raw: &[u8], compact: bool) -> Option<bool> {
        match self {
            Self::Stream(e) => e.promote(raw, compact),
            Self::List(_) | Self::Push(_) => list::promote(raw, compact),
        }
    }
}
pub(crate) enum Pages {
    Stream(stream::Pages),
    List(list::Pages),
}
#[derive(Debug)]
pub(crate) enum Patch {
    Stream(stream::Patch),
    List(list::Patch),
}
impl Pages {
    pub(crate) fn load(raw: &[u8], preserve: bool) -> io::Result<Self> {
        if raw.get(1) == Some(&b'l') {
            list::Pages::load(raw, preserve).map(Self::List)
        } else {
            stream::Pages::load(raw).map(Self::Stream)
        }
    }
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Stream(p) => p.len(),
            Self::List(p) => p.len(),
        }
    }
    pub(crate) fn count(&self) -> usize {
        match self {
            Self::Stream(p) => p.count(),
            Self::List(p) => p.count(),
        }
    }
    pub(crate) fn allocated(&self) -> usize {
        match self {
            Self::Stream(p) => p.allocated(),
            Self::List(p) => p.allocated(),
        }
    }
    pub(crate) fn write(&self, out: &mut impl io::Write) -> io::Result<()> {
        match self {
            Self::Stream(p) => p.write(out),
            Self::List(p) => p.write(out),
        }
    }
    pub(crate) fn can_stage(&self, bound: usize) -> bool {
        // No queued operation may delete and recreate a predecessor with different key metadata.
        matches!(self, Self::Stream(_)) || self.count() > bound
    }
    pub(crate) fn patch(&self) -> Patch {
        match self {
            Self::Stream(p) => Patch::Stream(p.patch()),
            Self::List(p) => Patch::List(p.patch()),
        }
    }
    pub(crate) fn view<'a>(&'a self, work: Option<&'a Patch>) -> SetView<'a> {
        match (self, work) {
            (Self::Stream(p), Some(Patch::Stream(x))) => SetView::Stream(p.view(Some(x))),
            (Self::Stream(p), None) => SetView::Stream(p.view(None)),
            (Self::List(p), Some(Patch::List(x))) => {
                if x.len() == 0 {
                    SetView::Bytes(None)
                } else {
                    SetView::List(p.view(Some(x)))
                }
            }
            (Self::List(p), None) => SetView::List(p.view(None)),
            _ => unreachable!(),
        }
    }
    pub(crate) fn visible_count(&self, patch: &Patch) -> usize {
        match self.view(Some(patch)) {
            SetView::Stream(v) => v.count(),
            SetView::List(v) => v.count(),
            SetView::Bytes(None) => 0,
            _ => unreachable!(),
        }
    }
    pub(crate) fn publish(&mut self, work: &Patch) -> Option<Box<[u8]>> {
        match (self, work) {
            (Self::Stream(p), Patch::Stream(x)) => {
                p.publish(x);
                None
            }
            (Self::List(p), Patch::List(x)) => p.publish(x),
            _ => unreachable!(),
        }
    }
}
impl Patch {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Stream(p) => p.len(),
            Self::List(p) => p.len(),
        }
    }
    pub(crate) fn log(&self) -> &[u8] {
        match self {
            Self::Stream(p) => &p.log,
            Self::List(p) => &p.log,
        }
    }
    pub(crate) fn check(&self, base: &Pages) -> bool {
        match (self, base) {
            (Self::Stream(p), Pages::Stream(b)) => p.check(b),
            (Self::List(p), Pages::List(b)) => p.check(b),
            _ => false,
        }
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn apply(&mut self, base: &Pages, log: &[u8]) -> io::Result<()> {
        match (self, base) {
            (Self::Stream(p), Pages::Stream(b)) => p.apply(b, log),
            (Self::List(p), Pages::List(b)) => p.apply(b, log),
            _ => Err(super::corrupt()),
        }
    }
    pub(crate) fn edit(&mut self, base: &Pages, edit: SequenceEdit<'_, '_>) -> io::Result<bool> {
        match (self, base, edit) {
            (Self::Stream(p), Pages::Stream(b), SequenceEdit::Stream(e)) => p.edit(b, e),
            (Self::List(p), Pages::List(b), SequenceEdit::List(e)) => p.edit(b, e),
            (Self::List(p), Pages::List(b), SequenceEdit::Push(e)) => e.stage(p, b),
            _ => Err(wrong_type()),
        }
    }
}
