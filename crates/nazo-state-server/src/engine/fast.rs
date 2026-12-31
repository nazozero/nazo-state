include!(concat!(env!("OUT_DIR"), "/fast_commands.rs"));

impl FastCmd {
    #[inline(always)]
    pub(crate) fn slot(self) -> usize {
        self as usize
    }

    #[inline(always)]
    pub(crate) fn id(self) -> u16 {
        FAST_CMD_IDS[self as usize]
    }

    #[inline(always)]
    pub(crate) fn needs_command_clock(self, argc: usize) -> bool {
        matches!(
            self,
            Self::Setex
                | Self::Psetex
                | Self::Getex
                | Self::Expire
                | Self::Pexpire
                | Self::Expireat
                | Self::Pexpireat
                | Self::Ttl
                | Self::Pttl
        ) || (self == Self::Set && argc >= 5)
    }

    #[inline(always)]
    pub(crate) fn touches_storage(self) -> bool {
        !matches!(self, Self::Ping | Self::Echo)
    }

    #[inline(always)]
    pub(crate) fn is_write(self) -> bool {
        WRITES & (1 << self.slot()) != 0
    }

    #[inline(always)]
    pub(crate) fn deny_oom(self) -> bool {
        DENY_OOM & (1 << self.slot()) != 0
    }
}

/// ASCII case-insensitive recognition for the 25 core commands.
/// Every target byte is an uppercase ASCII letter (`0x41..=0x5A`), whose only
/// two preimages under `& 0xDF` are the uppercase and lowercase ASCII letters.
#[inline(always)]
pub(crate) fn fast_cmd(verb: &[u8]) -> Option<FastCmd> {
    const PING: u32 = u32::from_ne_bytes(*b"PING");
    const MGET: u32 = u32::from_ne_bytes(*b"MGET");
    const MSET: u32 = u32::from_ne_bytes(*b"MSET");
    const INCR: u32 = u32::from_ne_bytes(*b"INCR");
    const DECR: u32 = u32::from_ne_bytes(*b"DECR");
    const PTTL: u32 = u32::from_ne_bytes(*b"PTTL");
    const ECHO: u32 = u32::from_ne_bytes(*b"ECHO");
    match verb.len() {
        3 => match [verb[0] & 0xDF, verb[1] & 0xDF, verb[2] & 0xDF] {
            [b'G', b'E', b'T'] => Some(FastCmd::Get),
            [b'S', b'E', b'T'] => Some(FastCmd::Set),
            [b'D', b'E', b'L'] => Some(FastCmd::Del),
            [b'T', b'T', b'L'] => Some(FastCmd::Ttl),
            _ => None,
        },
        4 => match u32::from_ne_bytes([verb[0], verb[1], verb[2], verb[3]]) & 0xDFDF_DFDF {
            PING => Some(FastCmd::Ping),
            MGET => Some(FastCmd::Mget),
            MSET => Some(FastCmd::Mset),
            INCR => Some(FastCmd::Incr),
            DECR => Some(FastCmd::Decr),
            PTTL => Some(FastCmd::Pttl),
            ECHO => Some(FastCmd::Echo),
            _ => None,
        },
        _ => fast_cmd_long(verb),
    }
}

#[inline]
fn fast_cmd_long(verb: &[u8]) -> Option<FastCmd> {
    match verb.len() {
        5 => {
            if verb.eq_ignore_ascii_case(b"SETEX") {
                Some(FastCmd::Setex)
            } else if verb.eq_ignore_ascii_case(b"GETEX") {
                Some(FastCmd::Getex)
            } else {
                None
            }
        }
        6 => {
            let head = u32::from_ne_bytes([verb[0], verb[1], verb[2], verb[3]]) & 0xDFDF_DFDF;
            let tail = u16::from_ne_bytes([verb[4], verb[5]]) & 0xDFDF;
            const fn k6(s: &[u8; 6]) -> (u32, u16) {
                (
                    u32::from_ne_bytes([s[0], s[1], s[2], s[3]]),
                    u16::from_ne_bytes([s[4], s[5]]),
                )
            }
            const EXISTS: (u32, u16) = k6(b"EXISTS");
            const GETDEL: (u32, u16) = k6(b"GETDEL");
            const EXPIRE: (u32, u16) = k6(b"EXPIRE");
            const INCRBY: (u32, u16) = k6(b"INCRBY");
            const DECRBY: (u32, u16) = k6(b"DECRBY");
            const PSETEX: (u32, u16) = k6(b"PSETEX");
            const UNLINK: (u32, u16) = k6(b"UNLINK");
            const STRLEN: (u32, u16) = k6(b"STRLEN");
            match (head, tail) {
                EXISTS => Some(FastCmd::Exists),
                GETDEL => Some(FastCmd::Getdel),
                EXPIRE => Some(FastCmd::Expire),
                INCRBY => Some(FastCmd::Incrby),
                DECRBY => Some(FastCmd::Decrby),
                PSETEX => Some(FastCmd::Psetex),
                UNLINK => Some(FastCmd::Unlink),
                STRLEN => Some(FastCmd::Strlen),
                _ => None,
            }
        }
        7 => {
            if verb.eq_ignore_ascii_case(b"PERSIST") {
                Some(FastCmd::Persist)
            } else if verb.eq_ignore_ascii_case(b"PEXPIRE") {
                Some(FastCmd::Pexpire)
            } else {
                None
            }
        }
        8 if verb.eq_ignore_ascii_case(b"EXPIREAT") => Some(FastCmd::Expireat),
        9 if verb.eq_ignore_ascii_case(b"PEXPIREAT") => Some(FastCmd::Pexpireat),
        _ => None,
    }
}
