//! Immutable command identities used by admission and observations. Looking up
//! a command does not decode key specifications or copy arbitrary key bytes.
use crate::resp::Args;
use std::cell::Cell;

pub(crate) struct Metadata {
    pub(crate) lookup: &'static str,
    pub(crate) canonical: &'static [u8],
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

#[derive(Clone, Copy, Eq, PartialEq)]
enum Catalog {
    Native,
    #[cfg(feature = "sentinel")]
    Sentinel,
}
impl Catalog {
    #[inline]
    fn current() -> Self {
        #[cfg(feature = "sentinel")]
        if crate::sentinel::enabled() {
            return Self::Sentinel;
        }
        Self::Native
    }

    #[inline]
    fn parts(self) -> (&'static [Metadata], &'static [u16], usize) {
        match self {
            Self::Native => (COMMANDS, COMMANDS_SLOTS, COMMANDS_MAX),
            #[cfg(feature = "sentinel")]
            Self::Sentinel => (
                SENTINEL_COMMANDS,
                SENTINEL_COMMANDS_SLOTS,
                SENTINEL_COMMANDS_MAX,
            ),
        }
    }

    fn find(
        self,
        raw: impl Iterator<Item = u8> + Clone,
        len: usize,
    ) -> Option<(usize, &'static Metadata)> {
        let (all, slots, maximum) = self.parts();
        find_in(all, slots, maximum, raw, len)
    }
}

#[inline]
pub(crate) fn names() -> &'static [Metadata] {
    Catalog::current().parts().0
}

// Open-addressed slots are built from the immutable registered names. Both
// hits and misses compare the full bytes, so a hash collision cannot change
// authorization or command identity. The maximum length bounds unknown input.
fn find(raw: impl Iterator<Item = u8> + Clone, len: usize) -> Option<(usize, &'static Metadata)> {
    Catalog::current().find(raw, len)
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

#[derive(Clone, Copy)]
struct Root {
    catalog: Catalog,
    entry: Option<(usize, &'static Metadata)>,
}

/// One borrowed command may share its immutable root identity across dispatch
/// and observations. Binding it neither resolves the name nor validates arity.
pub(crate) struct Command<'a> {
    args: Args<'a>,
    root: Cell<Option<Root>>,
}
impl<'a> Command<'a> {
    #[inline]
    pub(crate) fn new(args: Args<'a>) -> Self {
        Self {
            args,
            root: Cell::new(None),
        }
    }

    #[inline]
    pub(crate) fn args(&self) -> Args<'a> {
        self.args
    }

    #[inline]
    fn root(&self) -> Option<(usize, &'static Metadata)> {
        self.root_for_catalog(Catalog::current())
    }

    fn root_for_catalog(&self, catalog: Catalog) -> Option<(usize, &'static Metadata)> {
        if let Some(root) = self.root.get()
            && root.catalog == catalog
        {
            return root.entry;
        }
        let verb = self.args.at(0);
        let entry = catalog.find(verb.iter().copied(), verb.len());
        self.root.set(Some(Root { catalog, entry }));
        entry
    }

    #[inline]
    pub(crate) fn canonical(&self) -> Option<&'static [u8]> {
        self.root().map(|(_, metadata)| metadata.canonical)
    }

    #[inline]
    pub(crate) fn resolve(&self) -> Option<(usize, &'static Metadata)> {
        let entry = self.root()?;
        if entry.1.family
            && let Some(sub) = self.args.get(1)
        {
            // Child lookup keeps its own current-catalog observation, as in
            // resolve(Args). A root cached before Sentinel initialization must
            // never supply a stale index to a later observation.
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

    fn with_command(words: &[&[u8]], check: impl FnOnce(&Command<'_>)) {
        let mut data = Vec::new();
        let spans: Vec<_> = words
            .iter()
            .map(|word| {
                let start = data.len();
                data.extend_from_slice(word);
                (start, data.len())
            })
            .collect();
        check(&Command::new(Args::from_spans(&data, &spans)));
    }

    fn identity(entry: Option<(usize, &'static Metadata)>) -> Option<(usize, &'static str)> {
        entry.map(|(index, metadata)| (index, metadata.lookup))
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
                assert_eq!(metadata.canonical, name.as_bytes().to_ascii_uppercase());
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

    #[test]
    fn bound_identity_is_lazy_and_preserves_raw_resolution() {
        // Merely binding arguments must not inspect a verb or enforce arity.
        let empty = Command::new(Args::from_spans(&[], &[]));
        assert_eq!(empty.args().len(), 0);
        assert!(empty.root.get().is_none());

        let cases: &[&[&[u8]]] = &[
            &[b"gEt", b"\0\xffkey"],
            &[b"GET"],
            &[b"SET", b"key"],
            &[b"MGET", b"CONFIG", b"GET"],
            &[b"CoNfIg"],
            &[b"CoNfIg", b"GeT", b"*"],
            &[b"CONFIG", b"unknown"],
            &[b"CONFIG", b"\xff"],
            &[b"CoNfIg|GeT"],
            &[b""],
            &[b"GET\0"],
            &[b"\xffGET"],
            &[b"not-a-command"],
        ];
        for words in cases {
            with_command(words, |command| {
                assert!(command.root.get().is_none());
                let args = command.args();
                let expected = identity(resolve(args));
                assert_eq!(identity(command.resolve()), expected, "{words:?}");
                assert_eq!(
                    command.canonical(),
                    named(args.at(0)).map(|(_, metadata)| metadata.canonical),
                    "{words:?}",
                );
                assert_eq!(identity(command.resolve()), expected, "{words:?}");
                // Unknown roots cache None as a completed lookup too.
                assert!(command.root.get().is_some());
            });
        }
        with_command(&[&[b'X'; 1024]], |command| {
            assert!(command.canonical().is_none());
            assert!(command.resolve().is_none());
        });
    }

    #[cfg(feature = "sentinel")]
    #[test]
    fn bound_root_revalidates_catalog_without_changing_global_mode() {
        with_command(&[b"GET", b"key"], |command| {
            assert_eq!(
                command
                    .root_for_catalog(Catalog::Native)
                    .map(|(_, metadata)| metadata.lookup),
                Some("get"),
            );
            assert!(command.root_for_catalog(Catalog::Sentinel).is_none());
            assert!(command.root_for_catalog(Catalog::Sentinel).is_none());
        });

        // A cached miss and a shared name must also be keyed by catalog; an
        // index in one immutable table cannot be reused in the other table.
        for word in [b"SENTINEL".as_slice(), b"PING"] {
            with_command(&[word], |command| {
                for catalog in [Catalog::Native, Catalog::Sentinel] {
                    assert_eq!(
                        identity(command.root_for_catalog(catalog)),
                        identity(catalog.find(word.iter().copied(), word.len())),
                    );
                    assert!(
                        command
                            .root
                            .get()
                            .is_some_and(|root| root.catalog == catalog)
                    );
                }
            });
        }
    }
}
