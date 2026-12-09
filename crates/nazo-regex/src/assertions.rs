//! Boolean Thompson simulation with byte-boundary assertions. A state is
//! visited once per input position; matching never backtracks or allocates
//! capture buffers. Scratch storage is reused across array values.
use regex_automata::{
    nfa::thompson::{NFA, State},
    util::{look::Look, primitives::StateID},
};

#[derive(Debug)]
pub(super) struct Cache {
    seen: Vec<u32>,
    generation: u32,
    active: Vec<StateID>,
    next: Vec<StateID>,
    pending: Vec<StateID>,
}

impl Cache {
    pub(super) fn new(states: usize) -> Self {
        Self {
            seen: vec![0; states],
            generation: 0,
            active: Vec::new(),
            next: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub(super) fn is_match(&mut self, nfa: &NFA, value: &[u8]) -> bool {
        self.active.clear();
        self.next.clear();
        for at in 0..=value.len() {
            self.generation = self.generation.wrapping_add(1);
            if self.generation == 0 {
                self.seen.fill(0);
                self.generation = 1;
            }
            self.pending.clear();
            self.pending.extend_from_slice(&self.active);
            self.pending.push(nfa.start_anchored());
            while let Some(id) = self.pending.pop() {
                let seen = &mut self.seen[id.as_usize()];
                if *seen == self.generation {
                    continue;
                }
                *seen = self.generation;
                let target = match nfa.state(id) {
                    State::Look { look, next } => {
                        if accepts(*look, value, at) {
                            self.pending.push(*next);
                        }
                        None
                    }
                    State::Union { alternates } => {
                        self.pending.extend_from_slice(alternates);
                        None
                    }
                    State::BinaryUnion { alt1, alt2 } => {
                        self.pending.extend([*alt1, *alt2]);
                        None
                    }
                    State::Capture { next, .. } => {
                        self.pending.push(*next);
                        None
                    }
                    State::Match { .. } => return true,
                    State::Fail => None,
                    State::ByteRange { trans } => value
                        .get(at)
                        .filter(|&&byte| trans.matches_byte(byte))
                        .map(|_| trans.next),
                    State::Sparse(trans) => {
                        value.get(at).and_then(|&byte| trans.matches_byte(byte))
                    }
                    State::Dense(trans) => value.get(at).and_then(|&byte| trans.matches_byte(byte)),
                };
                if let Some(target) = target {
                    self.next.push(target);
                }
            }
            std::mem::swap(&mut self.active, &mut self.next);
            self.next.clear();
        }
        false
    }
}

fn accepts(look: Look, value: &[u8], at: usize) -> bool {
    let previous = at.checked_sub(1).and_then(|i| value.get(i)).copied();
    let following = value.get(at).copied();
    let word = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
    let left = word(previous);
    let right = word(following);
    // NUL satisfies end assertions while normal transitions continue through it.
    let end = following.is_none_or(|b| b == 0);
    match look {
        Look::Start => at == 0,
        Look::End => end,
        Look::StartLF => at == 0 || previous == Some(b'\n'),
        Look::EndLF => end || following == Some(b'\n'),
        Look::WordAscii => at == 0 || end || left != right,
        Look::WordAsciiNegate => at != 0 && !end && left == right,
        Look::WordStartAscii => !left && right,
        Look::WordEndAscii => left && !right,
        _ => unreachable!("the byte front end emits only ASCII assertions"),
    }
}
