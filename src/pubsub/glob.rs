//! Binary Redis glob bytecode. Literals use two bytes; only character classes
//! need a 256-bit membership set. Compile once per distinct subscription;
//! matching neither allocates nor recurses.
const ANY: u16 = 256;
const STAR: u16 = 257;
const CLASS: u16 = 258;
const NEVER: u16 = 259;

pub(super) struct Glob(Vec<u16>, bool);

impl Glob {
    pub(super) fn new(mut input: &[u8]) -> Self {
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
                        // Redis's byte ranges compare promoted signed chars,
                        // including a range crossing 0x7f/0x80.
                        let (from, to) = (i16::from(from as i8), i16::from(to as i8));
                        for v in from.min(to)..=from.max(to) {
                            let v = v as u8;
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
        // Match Redis's recursion-depth guard without a recursive matcher.
        Self(program, stars - usize::from(last_star) > 1000)
    }

    pub(super) fn matches(&self, key: &[u8]) -> bool {
        // Redis only consumes trailing stars after consuming a string byte.
        // In particular '*' does not match an initially empty channel.
        if key.is_empty() || self.1 {
            return key.is_empty() && self.0.is_empty();
        }
        let (mut i, mut j) = (0, 0);
        let mut star = None;
        while let Some(&value) = key.get(j) {
            let token = self.0.get(i).copied().unwrap_or(NEVER);
            if token == STAR {
                i += 1;
                if i == self.0.len() {
                    return true;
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
                return false;
            }
        }
        self.0[i..].iter().all(|token| *token == STAR)
    }
}
