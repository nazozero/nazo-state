use super::{LongDouble, Native, NativeBackend, WriteIntent, decode_string, invalid};
use crate::time::Instant;
use crate::{Change, Codec, DecimalI64, EntryRef};
use std::io;

#[derive(Clone, Copy)]
pub enum Increment {
    Integer {
        amount: i64,
        lower: i64,
        upper: i64,
    },
    Float {
        amount: LongDouble,
        lower: LongDouble,
        upper: LongDouble,
    },
}

#[derive(Clone, Copy, Default)]
pub enum IncrementExpiry {
    #[default]
    Preserve,
    Persist,
    At(Instant),
}

#[derive(Clone, Copy)]
pub struct IncrementOptions {
    pub increment: Increment,
    pub saturate: bool,
    pub expiry: IncrementExpiry,
    pub expire_if_persistent: bool,
}

impl Default for IncrementOptions {
    fn default() -> Self {
        Self {
            increment: Increment::Integer {
                amount: 1,
                lower: i64::MIN,
                upper: i64::MAX,
            },
            saturate: false,
            expiry: IncrementExpiry::Preserve,
            expire_if_persistent: false,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum IncrementReply {
    Integer {
        value: i64,
        applied: i64,
    },
    Float {
        value: LongDouble,
        applied: LongDouble,
    },
}

impl IncrementReply {
    fn stored_value(&self) -> Vec<u8> {
        match self {
            Self::Integer { value, .. } => value.to_string().into_bytes(),
            Self::Float { value, .. } => value.human().into_bytes(),
        }
    }
}

impl<B: NativeBackend> Native<B> {
    /// Increment an extended-precision decimal while preserving the key deadline.
    /// The current string is validated before the increment, matching Redis.
    pub fn incrbyfloat(&self, key: &[u8], increment: &[u8]) -> io::Result<String> {
        self.edit(key, |entry| {
            let old = entry
                .map(decode_string)
                .transpose()?
                .map(LongDouble::parse)
                .transpose()?
                .unwrap_or(LongDouble::ZERO);
            let amount = LongDouble::parse(increment)?;
            let value = old.plus(amount);
            if !value.is_finite() {
                return Err(invalid("ERR increment would produce NaN or Infinity"));
            }
            let text = value.human();
            Ok((Change::set(text.as_bytes().to_vec()), text))
        })
    }

    /// Apply a bounded increment and its optional deadline in one atomic update.
    pub fn increx(&self, key: &[u8], options: IncrementOptions) -> io::Result<IncrementReply> {
        validate(options)?;
        let now = self.0.native_time_instant();
        self.0
            .native_indexed_update(key, WriteIntent::All, |entry| {
                match change(entry, options, now) {
                    Ok((edit, result)) => (edit, Ok(result)),
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
    }
}

fn validate(options: IncrementOptions) -> io::Result<()> {
    let reversed = match options.increment {
        Increment::Integer { lower, upper, .. } => lower > upper,
        Increment::Float {
            amount,
            lower,
            upper,
        } => {
            if !amount.is_finite() {
                return Err(invalid("ERR BYFLOAT increment cannot be Infinity"));
            }
            lower > upper
        }
    };
    if reversed {
        return Err(invalid("ERR LBOUND can't be greater than UBOUND"));
    }
    if options.expire_if_persistent && !matches!(options.expiry, IncrementExpiry::At(_)) {
        return Err(invalid("ERR ENX flag requires an expiration"));
    }
    Ok(())
}

fn change(
    entry: Option<EntryRef<'_, [u8]>>,
    options: IncrementOptions,
    now: Instant,
) -> io::Result<(Change<Vec<u8>>, IncrementReply)> {
    let old = entry.map(|entry| decode_string(entry.value)).transpose()?;
    let reply = match options.increment {
        Increment::Integer {
            amount,
            lower,
            upper,
        } => {
            let old = old
                .map(DecimalI64::decode)
                .transpose()
                .map_err(|_| invalid("ERR value is not an integer or out of range"))?
                .unwrap_or(0);
            let sum = old.checked_add(amount);
            let outside = sum.is_none_or(|value| value < lower || value > upper);
            if outside && !options.saturate {
                return Ok((
                    Change::Keep,
                    IncrementReply::Integer {
                        value: old,
                        applied: 0,
                    },
                ));
            }
            let value = match sum {
                Some(value) => value.clamp(lower, upper),
                None => {
                    if amount >= 0 {
                        upper
                    } else {
                        lower
                    }
                }
            };
            let applied = value
                .checked_sub(old)
                .ok_or_else(|| invalid("ERR applied increment would overflow"))?;
            IncrementReply::Integer { value, applied }
        }
        Increment::Float {
            amount,
            lower,
            upper,
        } => {
            let old = old
                .map(LongDouble::parse)
                .transpose()?
                .unwrap_or(LongDouble::ZERO);
            if !old.is_finite() {
                return Err(invalid("ERR value cannot be Infinity"));
            }
            let sum = old.plus(amount);
            let outside = !sum.is_finite() || sum < lower || sum > upper;
            if outside && !options.saturate {
                return Ok((
                    Change::Keep,
                    IncrementReply::Float {
                        value: old,
                        applied: LongDouble::ZERO,
                    },
                ));
            }
            let value = if !sum.is_finite() {
                if amount >= LongDouble::ZERO {
                    upper
                } else {
                    lower
                }
            } else if sum > upper {
                upper
            } else if sum < lower {
                lower
            } else {
                sum
            };
            let applied = value.minus(old);
            if !applied.is_finite() {
                return Err(invalid("ERR applied increment would be Infinity"));
            }
            IncrementReply::Float { value, applied }
        }
    };
    let old_deadline = entry.and_then(|entry| entry.expires_at);
    let expires_at = match options.expiry {
        IncrementExpiry::Preserve => old_deadline,
        IncrementExpiry::Persist => None,
        IncrementExpiry::At(_) if options.expire_if_persistent && old_deadline.is_some() => {
            old_deadline
        }
        IncrementExpiry::At(at) => {
            if at <= now {
                return Ok((
                    if entry.is_some() {
                        Change::Delete
                    } else {
                        Change::Keep
                    },
                    reply,
                ));
            }
            Some(at)
        }
    };
    Ok((
        Change::Put {
            value: reply.stored_value(),
            expires_at,
        },
        reply,
    ))
}
