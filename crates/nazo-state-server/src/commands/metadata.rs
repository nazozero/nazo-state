//! Immutable command identities used by admission and observations. Looking up
//! a command does not decode key specifications or copy arbitrary key bytes.
use crate::resp::Args;

struct Spec(&'static str, std::sync::OnceLock<serde_json::Value>);

// No pointers per row. Dormant capability metadata stays file-backed rather
// than dirtying a page at startup for each group of relocated addresses.
pub(crate) struct Details {
    flags: u16,
    categories: u16,
    tips: u16,
    module: u16,
    specs: u16,
    children: std::ops::Range<u16>,
    pub(crate) positions: [i8; 3],
    document: std::ops::Range<u32>,
}

impl Details {
    pub(crate) fn flags(&self) -> &'static [&'static str] {
        LISTS[self.flags as usize]
    }
    pub(crate) fn categories(&self) -> &'static [&'static str] {
        LISTS[self.categories as usize]
    }
    pub(super) fn tips(&self) -> &'static [&'static str] {
        LISTS[self.tips as usize]
    }
    pub(crate) fn module(&self) -> Option<&'static str> {
        MODULES[self.module as usize]
    }
    pub(super) fn children(&self) -> std::ops::Range<usize> {
        self.children.start as usize..self.children.end as usize
    }
    pub(super) fn specs(&self) -> &'static serde_json::Value {
        let spec = &SPECS[self.specs as usize];
        spec.1
            .get_or_init(|| serde_json::from_str(spec.0).expect("compiled key specification"))
    }
}

pub(crate) struct Metadata {
    detail: u16,
    pub(crate) lookup: &'static str,
    pub(crate) display: &'static str,
    pub(crate) arity: i64,
    pub(crate) family: bool,
    pub(crate) skip_slowlog: bool,
    pub(crate) writes: bool,
    pub(crate) deny_oom: bool,
    pub(crate) allow_busy: bool,
    pub(crate) no_auth: bool,
    #[cfg(test)]
    pub(crate) no_script: bool,
}

impl Metadata {
    /// Internal effects are distinct from the public COMMAND INFO flags:
    /// PFCOUNT refreshes its persisted cardinality cache; publishing can
    /// propagate effects. Redis forbids all three in read-only scripts even
    /// though its exported catalog marks none as a write.
    #[cfg(feature = "lua")]
    pub(crate) fn script_writes(&self) -> bool {
        self.writes || matches!(self.lookup, "pfcount" | "publish" | "spublish")
    }

    // The public catalog represents a fixed or minimum count. Preserve its
    // wire description while checking bounded option lists and tuples in
    // the same way for standalone commands, MULTI and scripts.
    pub(crate) fn accepts_execution_arity(&self, argc: usize) -> bool {
        self.accepts_arity(argc)
            && match self.lookup {
                "json.arrappend" => argc >= 4,
                "json.arrindex" => argc <= 6,
                "json.objkeys" | "json.resp" | "json.clear" | "json.del" | "json.forget"
                | "json.type" | "json.arrlen" | "json.strlen" | "json.objlen" => argc <= 3,
                "json.mset" | "ts.madd" => (argc - 1).is_multiple_of(3),
                "ts.createrule" => argc <= 7,
                _ => true,
            }
    }

    #[inline]
    pub(crate) fn accepts_arity(&self, argc: usize) -> bool {
        let argc = argc as i64;
        if self.arity >= 0 {
            argc == self.arity
        } else {
            argc >= -self.arity
        }
    }

    pub(crate) fn details(&self) -> &'static Details {
        &DETAILS[self.detail as usize]
    }

    pub(super) fn document(&self, out: &mut Vec<u8>, resp3: bool) {
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/doc_fragments.bin"));
        let range = &self.details().document;
        for &token in &DOC_TOKENS[range.start as usize..range.end as usize] {
            let at = DOC_PIECES[token as usize][usize::from(resp3)] as usize;
            let len = u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
            out.extend_from_slice(&bytes[at + 2..at + 2 + len]);
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/command_metadata.rs"));

#[inline]
pub(crate) fn names() -> &'static [Metadata] {
    #[cfg(feature = "sentinel")]
    if crate::sentinel::enabled() {
        return SENTINEL_COMMANDS;
    }
    COMMANDS
}

// Open-addressed slots are built from the immutable registered names. Both
// hits and misses compare the full bytes, so a hash collision cannot change
// authorization or command identity. The maximum length bounds unknown input.
fn find(raw: impl Iterator<Item = u8> + Clone, len: usize) -> Option<(u16, &'static Metadata)> {
    #[cfg(feature = "sentinel")]
    let (all, slots, maximum) = if crate::sentinel::enabled() {
        (
            SENTINEL_COMMANDS,
            SENTINEL_COMMANDS_SLOTS,
            SENTINEL_COMMANDS_MAX,
        )
    } else {
        (COMMANDS, COMMANDS_SLOTS, COMMANDS_MAX)
    };
    #[cfg(not(feature = "sentinel"))]
    let (all, slots, maximum) = (COMMANDS, COMMANDS_SLOTS, COMMANDS_MAX);
    find_in(all, slots, maximum, raw, len)
}

fn find_in(
    all: &'static [Metadata],
    slots: &[u16],
    maximum: usize,
    raw: impl Iterator<Item = u8> + Clone,
    len: usize,
) -> Option<(u16, &'static Metadata)> {
    if len > maximum {
        return None;
    }
    let hash = raw.clone().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x100000001b3)
    });
    let mut at = hash as usize & (slots.len() - 1);
    loop {
        let index = slots[at];
        if index == u16::MAX {
            return None;
        }
        let metadata = &all[usize::from(index)];
        if metadata.lookup.len() == len
            && metadata
                .lookup
                .bytes()
                .eq(raw.clone().map(|byte| byte.to_ascii_lowercase()))
        {
            return Some((index, metadata));
        }
        at = (at + 1) & (slots.len() - 1);
    }
}

#[inline]
pub(crate) fn named(raw: &[u8]) -> Option<(u16, &'static Metadata)> {
    find(raw.iter().copied(), raw.len())
}

#[inline]
pub(crate) fn child(name: &Metadata, sub: &[u8]) -> Option<(u16, &'static Metadata)> {
    if !name.family {
        return None;
    }
    find(
        name.lookup.bytes().chain(*b"|").chain(sub.iter().copied()),
        name.lookup.len().checked_add(1)?.checked_add(sub.len())?,
    )
}

#[inline]
pub(crate) fn resolve(args: Args<'_>) -> Option<(u16, &'static Metadata)> {
    let entry = named(args.at(0))?;
    if entry.1.family
        && let Some(sub) = args.get(1)
    {
        Some(child(entry.1, sub).unwrap_or(entry))
    } else {
        Some(entry)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/commands/metadata.rs"]
mod tests;
