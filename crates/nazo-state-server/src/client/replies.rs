//! Connection-local reply suppression. Pushes have an independent delivery
//! path. SKIP advances only after a top-level command, including a blocked
//! command's eventual completion; commands inside EXEC do not advance it.
use crate::resp::{self, Args};

#[derive(Clone, Copy, Default)]
pub(crate) struct ReplyState {
    off: bool,
    skip: bool,
    next: bool,
}

impl ReplyState {
    #[inline(always)]
    pub(crate) fn is_default(&self) -> bool {
        !self.off && !self.skip && !self.next
    }

    pub(crate) fn enabled(&self) -> bool {
        !self.off && !self.skip
    }

    pub(crate) fn filter(&self, out: &mut Vec<u8>, start: usize) {
        if !self.enabled() {
            out.truncate(start);
        }
    }

    pub(crate) fn complete(&mut self) {
        self.skip = std::mem::take(&mut self.next);
    }

    pub(crate) fn reset(&mut self) {
        self.off = false;
        self.next = false;
    }

    pub(crate) fn command(&mut self, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        if !args.at(0).eq_ignore_ascii_case(b"CLIENT")
            || !args
                .get(1)
                .is_some_and(|sub| sub.eq_ignore_ascii_case(b"REPLY"))
        {
            return false;
        }
        if args.len() != 3 {
            resp::wrong_arity(out, b"client|reply");
        } else if args.at(2).eq_ignore_ascii_case(b"ON") {
            self.off = false;
            self.skip = false;
            out.extend_from_slice(resp::OK);
        } else if args.at(2).eq_ignore_ascii_case(b"OFF") {
            self.off = true;
        } else if args.at(2).eq_ignore_ascii_case(b"SKIP") {
            if !self.off {
                self.next = true;
            }
        } else {
            resp::error(out, "-ERR syntax error");
        }
        true
    }
}
