//! Immutable command identities used by admission and observations. Looking up
//! a command does not decode key specifications or copy arbitrary key bytes.
use crate::resp::Args;

pub(crate) struct Metadata {
    pub(crate) lookup: &'static str,
    pub(crate) display: &'static str,
    pub(crate) arity: i64,
    pub(crate) family: bool,
    pub(crate) skip_slowlog: bool,
    pub(crate) writes: bool,
    pub(crate) allow_busy: bool,
    pub(crate) no_auth: bool,
    #[cfg(feature = "lua")]
    pub(crate) no_script: bool,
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
                assert_eq!(metadata.skip_slowlog, has("skip_slowlog"));
                assert_eq!(metadata.writes, has("write") || has("may_replicate"));
                assert_eq!(metadata.allow_busy, has("allow_busy"));
                assert_eq!(metadata.no_auth, has("no_auth"));
                #[cfg(feature = "lua")]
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

#[cfg(test)]
mod lua_capability_tests {
    use super::*;
    #[test]
    fn lua_capability_identity_and_documentation_share_the_scripting_group() {
        let docs: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_str(include_str!("documentation.json")).unwrap();
        let compiled: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_str(
            include_str!(concat!(env!("OUT_DIR"), "/command_documentation.json")),
        )
        .unwrap();
        for (name, document) in docs {
            if document.get("group").and_then(serde_json::Value::as_str) == Some("scripting") {
                assert_eq!(
                    named(name.as_bytes()).is_some(),
                    cfg!(feature = "lua"),
                    "{name}"
                );
                assert_eq!(
                    compiled.contains_key(&name),
                    cfg!(feature = "lua"),
                    "{name}"
                );
            }
        }
        assert!(named(b"watch").is_some());
        assert!(named(b"multi").is_some());
        assert!(named(b"exec").is_some());
    }
}
