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
    pub(super) positions: [i8; 3],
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
    pub(super) fn module(&self) -> Option<&'static str> {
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
fn find(raw: impl Iterator<Item = u8> + Clone, len: usize) -> Option<(usize, &'static Metadata)> {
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
) -> Option<(usize, &'static Metadata)> {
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
            return Some((usize::from(index), metadata));
        }
        at = (at + 1) & (slots.len() - 1);
    }
}

#[inline]
pub(crate) fn named(raw: &[u8]) -> Option<(usize, &'static Metadata)> {
    find(raw.iter().copied(), raw.len())
}

#[inline]
pub(crate) fn child(name: &Metadata, sub: &[u8]) -> Option<(usize, &'static Metadata)> {
    if !name.family {
        return None;
    }
    find(
        name.lookup.bytes().chain(*b"|").chain(sub.iter().copied()),
        name.lookup.len().checked_add(1)?.checked_add(sub.len())?,
    )
}

#[inline]
pub(crate) fn resolve(args: Args<'_>) -> Option<(usize, &'static Metadata)> {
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
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap;

    #[test]
    fn compact_metadata_preserves_compiled_catalogs() {
        for (all, slots, maximum, source) in [
            (
                COMMANDS,
                COMMANDS_SLOTS,
                COMMANDS_MAX,
                include_str!(concat!(env!("OUT_DIR"), "/command_catalog.json")),
            ),
            #[cfg(feature = "sentinel")]
            (
                SENTINEL_COMMANDS,
                SENTINEL_COMMANDS_SLOTS,
                SENTINEL_COMMANDS_MAX,
                include_str!("../sentinel/catalog.json"),
            ),
        ] {
            let catalog: BTreeMap<String, Vec<Value>> = serde_json::from_str(source).unwrap();
            assert_eq!(all.len(), catalog.len());
            for (metadata, (name, row)) in all.iter().zip(&catalog) {
                assert_eq!(metadata.lookup, name);
                assert_eq!(metadata.display, row[0].as_str().unwrap());
                assert_eq!(metadata.arity, row[1].as_i64().unwrap());
                let flags = row[2].as_array().unwrap();
                let has = |flag: &str| flags.iter().any(|value| value == flag);
                let detail = metadata.details();
                assert_eq!(row[2], serde_json::json!(detail.flags()));
                assert_eq!(row[6], serde_json::json!(detail.categories()));
                assert_eq!(row[7], serde_json::json!(detail.tips()));
                assert_eq!(&row[8], detail.specs());
                for (n, pos) in detail.positions.iter().enumerate() {
                    assert_eq!(row[n + 3], *pos);
                }
                let prefix = format!("{name}|");
                assert!(
                    all[detail.children()].iter().map(|v| v.lookup).eq(catalog
                        .keys()
                        .filter(|key| key.starts_with(&prefix))
                        .map(String::as_str))
                );
                assert_eq!(metadata.skip_slowlog, has("skip_slowlog"));
                assert_eq!(metadata.writes, has("write") || has("may_replicate"));
                assert_eq!(metadata.deny_oom, has("denyoom"));
                assert_eq!(metadata.allow_busy, has("allow_busy"));
                assert_eq!(metadata.no_auth, has("no_auth"));
                assert_eq!(metadata.no_script, has("noscript"));
                assert_eq!(
                    metadata.family,
                    catalog
                        .keys()
                        .any(|other| other.starts_with(&format!("{name}|"))),
                );
                let mixed = name.to_ascii_uppercase();
                assert_eq!(
                    find_in(all, slots, maximum, mixed.bytes(), mixed.len())
                        .unwrap()
                        .1
                        .lookup,
                    name,
                );
                // Appending any byte must not alias an existing identity,
                // including collisions inside the same probe chain.
                let unknown = format!("{name}\0");
                assert!(find_in(all, slots, maximum, unknown.bytes(), unknown.len()).is_none());
            }
        }
    }

    #[test]
    fn ordinary_arguments_are_never_subcommands() {
        let (_, get) = named(b"gEt").unwrap();
        assert!(!get.family);
        assert!(child(get, &vec![b'x'; 1024 * 1024]).is_none());
        assert!(named(&[0xff, b'a']).is_none());
        assert!(named(&[b'X'; 1024]).is_none());
        let (_, config) = named(b"CoNfIg").unwrap();
        assert!(child(config, b"unknown").is_none());
        assert!(child(config, b"\xff").is_none());
        assert_eq!(child(config, b"GeT").unwrap().1.lookup, "config|get");
        assert_eq!(child(config, b"SeT").unwrap().1.lookup, "config|set");
    }
}
