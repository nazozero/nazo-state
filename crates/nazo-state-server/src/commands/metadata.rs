//! Immutable command identities used by admission and observations. Looking up
//! a command does not decode key specifications or copy arbitrary key bytes.
use crate::resp::Args;
use std::cell::Cell;

/// A compile-time identity for an exact native dispatch literal. The sentinel
/// represents a literal which is absent from the compiled native catalog.
#[derive(Clone, Copy)]
pub(crate) struct NativeIndex(u16);

impl NativeIndex {
    #[inline]
    fn in_native_catalog(self, native: bool) -> Option<Option<(usize, &'static Metadata)>> {
        if !native {
            return None;
        }
        Some((self.0 != u16::MAX).then(|| {
            let index = usize::from(self.0);
            (index, &COMMANDS[index])
        }))
    }
}

pub(crate) struct Metadata {
    pub(crate) lookup: &'static str,
    pub(crate) display: &'static str,
    pub(crate) arity: i64,
    pub(crate) family: bool,
    pub(crate) skip_slowlog: bool,
    pub(crate) writes: bool,
    pub(crate) allow_busy: bool,
    pub(crate) no_auth: bool,
    #[cfg(any(feature = "lua", test))]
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

/// Records only the identity proved by a native dispatch arm. Borrowing the
/// original arguments neither resolves a name nor changes argument ownership.
pub(crate) struct Receipt<'a> {
    args: &'a Args<'a>,
    native: Cell<Option<NativeIndex>>,
}

impl<'a> Receipt<'a> {
    #[inline]
    pub(crate) fn new(args: &'a Args<'a>) -> Self {
        Self {
            args,
            native: Cell::new(None),
        }
    }

    #[inline]
    pub(crate) fn args(&self) -> Args<'a> {
        *self.args
    }

    #[inline]
    pub(crate) fn record_native(&self, index: NativeIndex) {
        self.native.set(Some(index));
    }

    #[inline]
    pub(crate) fn resolve(&self) -> Option<(usize, &'static Metadata)> {
        let Some(index) = self.native.get() else {
            return resolve(self.args());
        };
        #[cfg(feature = "sentinel")]
        let native = !crate::sentinel::enabled();
        #[cfg(not(feature = "sentinel"))]
        let native = true;
        // An outer None invalidates the receipt for a different catalog. An
        // inner None is a proved absence from the immutable native catalog.
        let Some(entry) = index.in_native_catalog(native) else {
            return resolve(self.args());
        };
        let entry = entry?;
        if entry.1.family
            && let Some(sub) = self.args.get(1)
        {
            // Child identity still observes the current catalog independently.
            Some(child(entry.1, sub).unwrap_or(entry))
        } else {
            Some(entry)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn with_args(words: &[&[u8]], check: impl FnOnce(&Args<'_>)) {
        let mut bytes = Vec::new();
        let spans: Vec<_> = words
            .iter()
            .map(|word| {
                let start = bytes.len();
                bytes.extend_from_slice(word);
                (start, bytes.len())
            })
            .collect();
        let args = Args::from_spans(&bytes, &spans);
        check(&args);
    }

    fn identity(entry: Option<(usize, &'static Metadata)>) -> Option<(usize, &'static str)> {
        entry.map(|(index, metadata)| (index, metadata.lookup))
    }

    #[test]
    fn native_literal_constants_cover_compiled_catalog() {
        assert_eq!(NATIVE_LITERAL_INDICES.len(), COMMANDS.len());
        for (index, literal) in NATIVE_LITERAL_INDICES.iter().enumerate() {
            let entry = literal.in_native_catalog(true).unwrap().unwrap();
            assert_eq!(entry.0, index);
            assert!(std::ptr::eq(entry.1, &COMMANDS[index]));
            let raw = COMMANDS[index].lookup.to_ascii_uppercase();
            assert_eq!(
                identity(Some(entry)),
                identity(find_in(
                    COMMANDS,
                    COMMANDS_SLOTS,
                    COMMANDS_MAX,
                    raw.bytes(),
                    raw.len(),
                )),
            );
        }
    }

    #[test]
    fn native_literal_misses_do_not_alias_registered_commands() {
        const MISSING: &[NativeIndex] = &[
            native_literal(b"NZSYNC"),
            native_literal(b"NZCHECKPOINT"),
            native_literal(b"BITCONVERT"),
            native_literal(b"BITROAROP"),
            native_literal(b"GET\0"),
            native_literal(b"\xffGET"),
            native_literal(b"get"),
            native_literal(&[b'X'; 128]),
        ];
        for literal in MISSING {
            assert!(literal.in_native_catalog(true).unwrap().is_none());
            assert!(literal.in_native_catalog(false).is_none());
        }
    }

    #[test]
    fn receipt_preserves_raw_arguments_and_family_resolution() {
        const GET: NativeIndex = native_literal(b"GET");
        const SET: NativeIndex = native_literal(b"SET");
        const MGET: NativeIndex = native_literal(b"MGET");
        const CLIENT: NativeIndex = native_literal(b"CLIENT");
        const NZSYNC: NativeIndex = native_literal(b"NZSYNC");
        let cases: &[(&[&[u8]], NativeIndex)] = &[
            (&[b"gEt", b"\xff\0"], GET),
            (&[b"GET"], GET),
            (&[b"sEt", b"key", b"\0\xff"], SET),
            (&[b"SET", b"key"], SET),
            (&[b"MgEt", b"\0", b"\xff"], MGET),
            (&[b"cLiEnT", b"Id"], CLIENT),
            (&[b"CLIENT", b"unknown"], CLIENT),
            (&[b"CLIENT", b"\xff"], CLIENT),
            (&[b"CLIENT"], CLIENT),
            (&[b"NZSYNC"], NZSYNC),
        ];
        for &(words, literal) in cases {
            with_args(words, |args| {
                let receipt = Receipt::new(args);
                assert!(receipt.native.get().is_none());
                let expected = identity(resolve(*args));
                assert_eq!(identity(receipt.resolve()), expected);
                assert!(receipt.native.get().is_none());
                receipt.record_native(literal);
                assert_eq!(identity(receipt.resolve()), expected);
                for (at, word) in words.iter().enumerate() {
                    assert_eq!(receipt.args().at(at), *word);
                }
            });
        }
    }

    #[test]
    fn unrecorded_receipt_keeps_full_names_and_unknown_input() {
        let long = [b'X'; 128];
        let cases: &[&[&[u8]]] = &[
            &[b"cLiEnT|Id"],
            &[b"CoNfIg", b"GeT", b"*"],
            &[b"GET\0"],
            &[b"\xffGET"],
            &[b"unknown"],
            &[&long],
            &[b""],
        ];
        for &words in cases {
            with_args(words, |args| {
                let receipt = Receipt::new(args);
                assert_eq!(identity(receipt.resolve()), identity(resolve(*args)));
                assert!(receipt.native.get().is_none());
            });
        }
    }

    #[cfg(feature = "sentinel")]
    #[test]
    fn receipt_catalog_gate_revalidates_native_hits_and_misses() {
        const CASES: &[(&[u8], NativeIndex)] = &[
            (b"GET", native_literal(b"GET")),
            (b"PING", native_literal(b"PING")),
            (b"SENTINEL", native_literal(b"SENTINEL")),
        ];
        for &(raw, literal) in CASES {
            with_args(&[raw], |args| {
                let receipt = Receipt::new(args);
                receipt.record_native(literal);
                let index = receipt.native.get().unwrap();
                let before = index.in_native_catalog(true).unwrap();
                assert_eq!(
                    identity(before),
                    identity(find_in(
                        COMMANDS,
                        COMMANDS_SLOTS,
                        COMMANDS_MAX,
                        raw.iter().copied(),
                        raw.len(),
                    )),
                );
                // Simulate the catalog predicate, without setting the global
                // Sentinel OnceLock. Both a native hit and a native miss must
                // fall through to the newly selected catalog.
                assert!(index.in_native_catalog(false).is_none());
                let after = index.in_native_catalog(false).unwrap_or_else(|| {
                    find_in(
                        SENTINEL_COMMANDS,
                        SENTINEL_COMMANDS_SLOTS,
                        SENTINEL_COMMANDS_MAX,
                        raw.iter().copied(),
                        raw.len(),
                    )
                });
                assert_ne!(identity(before), identity(after));
                assert_eq!(
                    identity(index.in_native_catalog(true).unwrap()),
                    identity(before)
                );
            });
        }
    }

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
