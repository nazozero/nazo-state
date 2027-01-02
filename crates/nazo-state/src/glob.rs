//! Binary Redis glob bytecode. Literals use two bytes; only character classes
//! need a 256-bit membership set. Compile once per distinct pattern;
//! matching neither allocates nor recurses.
const ANY: u16 = 256;
const STAR: u16 = 257;
const CLASS: u16 = 258;
const NEVER: u16 = 259;

#[derive(Clone, PartialEq)]
pub struct ByteGlob(Vec<u16>);

impl ByteGlob {
    /// Key and ACL patterns compare byte ranges as unsigned values.
    pub fn new(input: &[u8]) -> Self {
        Self::compile(input, false)
    }

    pub(crate) fn channel(input: &[u8]) -> Self {
        Self::compile(input, true)
    }

    fn compile(mut input: &[u8], channel: bool) -> Self {
        // Flipping the sign bit maps signed channel ranges to unsigned order.
        let bias = if channel { 0x80 } else { 0 };
        let mut program = Vec::with_capacity(input.len().min(32));
        let mut last_star = false;
        let mut stars = 0;
        while let Some((&first, rest)) = input.split_first() {
            input = rest;
            match first {
                b'*' if last_star => (),
                b'*' => {
                    program.push(STAR);
                    stars += 1;
                }
                b'?' => program.push(ANY),
                b'\\' if !input.is_empty() => {
                    program.push(u16::from(input[0]));
                    input = &input[1..];
                }
                b'[' => {
                    let negated = input.first() == Some(&b'^');
                    if negated {
                        input = &input[1..];
                    }
                    let mut bits = [0u16; 16];
                    while let Some((&value, rest)) = input.split_first() {
                        input = rest;
                        if value == b']' {
                            break;
                        }
                        let (from, to) = match (value, input) {
                            (b'\\', [v, tail @ ..]) => {
                                input = tail;
                                (*v, *v)
                            }
                            (start, [b'-', end, tail @ ..]) => {
                                input = tail;
                                (start, *end)
                            }
                            (v, _) => (v, v),
                        };
                        let (from, to) = (from ^ bias, to ^ bias);
                        for v in from.min(to)..=from.max(to) {
                            let v = v ^ bias;
                            bits[usize::from(v) / 16] |= 1 << (v % 16);
                        }
                    }
                    if negated {
                        for word in &mut bits {
                            *word = !*word;
                        }
                    }
                    match bits.iter().map(|b| b.count_ones()).sum::<u32>() {
                        0 => program.push(NEVER),
                        1 => {
                            let (i, word) =
                                bits.iter().enumerate().find(|(_, b)| **b != 0).unwrap();
                            program.push((i * 16 + word.trailing_zeros() as usize) as u16);
                        }
                        256 => program.push(ANY),
                        _ => {
                            program.push(CLASS);
                            program.extend_from_slice(&bits);
                        }
                    }
                }
                value => program.push(u16::from(value)),
            }
            last_star = first == b'*';
        }
        // Pub/Sub rejects patterns beyond its recursion-depth limit.
        if channel && stars - usize::from(last_star) > 1000 {
            return Self(vec![NEVER]);
        }
        Self(program)
    }

    pub(crate) fn matches_channel(&self, key: &[u8]) -> bool {
        // A trailing star only applies after consuming a channel byte.
        if key.is_empty() {
            return self.0.is_empty();
        }
        self.run(key, false, None).unwrap()
    }

    /// Charge each matching step, including retries. None means the budget ran out.
    #[inline]
    pub fn matches_with_budget(&self, key: &[u8], budget: &mut usize) -> Option<bool> {
        self.run(key, false, Some(budget))
    }

    /// Match an already lowercased pattern against ASCII-folded input.
    pub fn matches_ascii_lowercase(&self, key: &[u8], mut budget: usize) -> bool {
        self.matches_ascii_lowercase_with_budget(key, &mut budget)
            .unwrap_or(false)
    }

    /// As in `matches_with_budget`, exhaustion is distinct from a non-match.
    pub fn matches_ascii_lowercase_with_budget(
        &self,
        key: &[u8],
        budget: &mut usize,
    ) -> Option<bool> {
        self.run(key, true, Some(budget))
    }

    #[inline]
    fn run(&self, key: &[u8], fold: bool, mut budget: Option<&mut usize>) -> Option<bool> {
        let (mut i, mut j) = (0, 0);
        let mut star = None;
        while let Some(&value) = key.get(j) {
            if let Some(remaining) = budget.as_deref_mut() {
                *remaining = remaining.checked_sub(1)?;
            }
            let value = if fold {
                value.to_ascii_lowercase()
            } else {
                value
            };
            let token = self.0.get(i).copied().unwrap_or(NEVER);
            if token == STAR {
                i += 1;
                if i == self.0.len() {
                    return Some(true);
                }
                star = Some((i, j));
                continue;
            }
            let (matched, width) = if token == CLASS {
                (
                    (self.0[i + 1 + usize::from(value) / 16] >> (value % 16)) & 1 != 0,
                    17,
                )
            } else {
                (token == ANY || token == u16::from(value), 1)
            };
            if matched {
                i += width;
                j += 1;
            } else if let Some((next, consumed)) = &mut star {
                *consumed += 1;
                i = *next;
                j = *consumed;
            } else {
                return Some(false);
            }
        }
        Some(self.0[i..].iter().all(|token| *token == STAR))
    }
}
