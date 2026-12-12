//! Immutable command identities used by admission and observations. Looking up
//! a command does not decode key specifications or copy arbitrary key bytes.
use crate::resp::Args;

/// An identity in the immutable native execution namespace. Registered names
/// share their metadata index; four execution-only names follow the catalog.
/// The unknown-name sentinel never denotes a metadata row or a literal arm.
#[derive(Clone, Copy)]
pub(crate) struct NativeIndex(u16);

impl NativeIndex {
    #[inline]
    pub(crate) const fn value(self) -> u16 {
        self.0
    }

    #[inline]
    fn in_native_catalog(self, native: bool) -> Option<Option<(usize, &'static Metadata)>> {
        if !native {
            return None;
        }
        let index = usize::from(self.0);
        Some(COMMANDS.get(index).map(|metadata| (index, metadata)))
    }
}

/// A constant pattern for an admitted dispatch literal. Reject an unregistered
/// literal at compile time instead of allowing it to match every unknown name.
pub(crate) struct Literal<const N: u16>;

impl<const N: u16> Literal<N> {
    pub(crate) const VALUE: u16 = {
        assert!(N < NATIVE_ID_LIMIT, "unknown native dispatch literal");
        N
    };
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

/// One native lookup borrowed from the original arguments. Execution and later
/// observations share the root identity; no child command is parsed eagerly.
pub(crate) struct NativeCall<'a> {
    args: &'a Args<'a>,
    native: NativeIndex,
}

impl<'a> NativeCall<'a> {
    #[inline]
    pub(crate) fn new(args: &'a Args<'a>) -> Self {
        let raw = args.at(0);
        let native = find_in(
            COMMANDS,
            COMMANDS_SLOTS,
            COMMANDS_MAX,
            raw.iter().copied(),
            raw.len(),
        )
        .map(|(index, _)| NativeIndex(index as u16))
        .unwrap_or_else(|| {
            NATIVE_EXECUTION_ONLY
                .iter()
                .find(|(name, _)| raw.eq_ignore_ascii_case(name))
                .map_or(NativeIndex(u16::MAX), |(_, index)| *index)
        });
        Self { args, native }
    }

    #[inline]
    pub(crate) fn args(&self) -> Args<'a> {
        *self.args
    }

    #[inline]
    pub(crate) fn index(&self) -> u16 {
        self.native.value()
    }

    #[inline]
    pub(crate) fn resolve(&self) -> Option<(usize, &'static Metadata)> {
        #[cfg(feature = "sentinel")]
        let native = !crate::sentinel::enabled();
        #[cfg(not(feature = "sentinel"))]
        let native = true;
        // Recheck the current catalog for each observation. A native miss is
        // reusable only while that same immutable catalog is selected.
        let Some(entry) = self.native.in_native_catalog(native) else {
            return resolve(self.args());
        };
        let entry = entry?;
        if entry.1.family
            && let Some(sub) = self.args.get(1)
        {
            // The child lookup retains its independent current-catalog read.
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
    use std::collections::{BTreeMap, BTreeSet};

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
    fn native_literal_constants_cover_compiled_catalog_without_aliases() {
        assert_eq!(NATIVE_LITERAL_INDICES.len(), COMMANDS.len());
        let mut unique = BTreeSet::new();
        for (index, literal) in NATIVE_LITERAL_INDICES.iter().enumerate() {
            assert!(unique.insert(literal.value()));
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
            with_args(&[raw.as_bytes()], |args| {
                assert_eq!(NativeCall::new(args).index(), literal.value());
            });
        }
        for &(raw, literal) in NATIVE_EXECUTION_ONLY {
            assert!(unique.insert(literal.value()));
            assert!(literal.in_native_catalog(true).unwrap().is_none());
            assert!(literal.value() < NATIVE_ID_LIMIT);
            assert_eq!(native_literal(raw).value(), literal.value());
        }
        assert_eq!(unique.len(), COMMANDS.len() + 4);
        assert!(!unique.contains(&u16::MAX));
    }

    #[test]
    fn execution_only_ids_are_distinct_and_case_insensitive() {
        for raw in [
            b"NzSyNc".as_slice(),
            b"nZcHeCkPoInT",
            b"BitConvert",
            b"bitroarop",
        ] {
            let uppercase = raw.to_ascii_uppercase();
            let expected = native_literal(&uppercase).value();
            assert_ne!(expected, u16::MAX);
            with_args(&[raw], |args| {
                let call = NativeCall::new(args);
                assert_eq!(call.index(), expected);
                assert!(call.native.in_native_catalog(true).unwrap().is_none());
                assert!(call.native.in_native_catalog(false).is_none());
                assert_eq!(identity(call.resolve()), identity(resolve(*args)));
            });
        }
    }

    #[test]
    fn native_call_preserves_arity_raw_arguments_and_deferred_family_resolution() {
        const GET: NativeIndex = native_literal(b"GET");
        const SET: NativeIndex = native_literal(b"SET");
        const MGET: NativeIndex = native_literal(b"MGET");
        const CLIENT: NativeIndex = native_literal(b"CLIENT");
        const CONFIG: NativeIndex = native_literal(b"CONFIG");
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
            (&[b"CoNfIg", b"GeT", b"*"], CONFIG),
        ];
        for &(words, root) in cases {
            with_args(words, |args| {
                let call = NativeCall::new(args);
                // Argument one cannot change the execution root, even when
                // a later observation resolves a registered family child.
                assert_eq!(call.index(), root.value());
                let expected = identity(resolve(*args));
                assert_eq!(identity(call.resolve()), expected);
                assert_eq!(identity(call.resolve()), expected);
                assert_eq!(call.index(), root.value());
                for (at, word) in words.iter().enumerate() {
                    assert_eq!(call.args().at(at), *word);
                }
            });
        }
    }

    #[test]
    fn native_call_keeps_full_names_and_unknown_bytes() {
        let long = [b'X'; 128];
        let cases: &[&[&[u8]]] = &[
            &[b"cLiEnT|Id"],
            &[b"GET\0"],
            &[b"\xffGET"],
            &[b"unknown"],
            &[&long],
            &[b""],
        ];
        for &words in cases {
            with_args(words, |args| {
                let call = NativeCall::new(args);
                let raw = words[0];
                let expected = find_in(
                    COMMANDS,
                    COMMANDS_SLOTS,
                    COMMANDS_MAX,
                    raw.iter().copied(),
                    raw.len(),
                );
                assert_eq!(call.index(), expected.map_or(u16::MAX, |(i, _)| i as u16));
                assert_eq!(identity(call.resolve()), identity(resolve(*args)));
                assert_eq!(call.args().at(0), raw);
            });
        }
        // Literal registration is deliberately uppercase-only; runtime
        // lookup accepts mixed case through the verified native catalog.
        assert_eq!(native_literal(b"get").value(), u16::MAX);
    }

    #[cfg(feature = "sentinel")]
    #[test]
    fn native_call_catalog_gate_revalidates_hits_and_misses() {
        for raw in [b"GET".as_slice(), b"PING", b"SENTINEL", b"NZSYNC"] {
            with_args(&[raw], |args| {
                let call = NativeCall::new(args);
                let index = call.native;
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
                // Simulate the changing predicate without setting the global
                // Sentinel OnceLock shared by unrelated parallel tests.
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
                if raw != b"NZSYNC" {
                    assert_ne!(identity(before), identity(after));
                } else {
                    assert!(after.is_none());
                }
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
