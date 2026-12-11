//! Reconstructed common oracle, revision 1. Both research roles use these bytes.
use super::{Args, validate_family};
use serde_json::Value;
use std::collections::BTreeMap;

fn validate(arguments: &[&[u8]]) -> (bool, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for argument in arguments {
        let start = bytes.len();
        bytes.extend_from_slice(argument);
        spans.push((start, bytes.len()));
    }
    let mut reply = Vec::new();
    let accepted = validate_family(Args::from_spans(&bytes, &spans), &mut reply);
    (accepted, reply)
}

#[test]
fn family_validation_preserves_exact_errors_and_subcommand_identity() {
    type Case<'a> = (&'a [&'a [u8]], bool, &'a [u8]);
    let cases: &[Case<'_>] = &[
        #[cfg(feature = "lua")]
        (
            &[b"FUNCTION"],
            false,
            b"-ERR wrong number of arguments for 'function' command\r\n",
        ),
        #[cfg(feature = "lua")]
        (
            &[b"fUnCtIoN", b"LoAd"],
            false,
            b"-ERR wrong number of arguments for 'function|load' command\r\n",
        ),
        #[cfg(feature = "lua")]
        (&[b"FUNCTION", b"LOAD", b"not executed"], true, b""),
        #[cfg(feature = "lua")]
        (
            &[b"FUNCTION", b"STATS", b"extra"],
            false,
            b"-ERR wrong number of arguments for 'function|stats' command\r\n",
        ),
        #[cfg(feature = "lua")]
        (&[b"FuNcTiOn", b"FlUsH"], true, b""),
        #[cfg(feature = "lua")]
        (
            &[b"FUNCTION", b"NoSuch"],
            false,
            b"-ERR unknown subcommand 'NoSuch'. Try FUNCTION HELP.\r\n",
        ),
        #[cfg(feature = "lua")]
        (
            &[b"FUNCTION", b"LoAd\0suffix"],
            false,
            b"-ERR unknown subcommand 'LoAd'. Try FUNCTION HELP.\r\n",
        ),
        #[cfg(feature = "lua")]
        (
            &[b"FUNCTION", b"\xff\r\n\0suffix"],
            false,
            b"-ERR unknown subcommand '\xff  '. Try FUNCTION HELP.\r\n",
        ),
        (
            &[b"CoNfIg", b"GeT"],
            false,
            b"-ERR wrong number of arguments for 'config|get' command\r\n",
        ),
        (&[b"CONFIG", b"GET", b"*"], true, b""),
        #[cfg(feature = "search")]
        (
            &[b"fT.cOnFiG", b"gEt"],
            false,
            b"-ERR wrong number of arguments for 'FT.CONFIG|GET' command\r\n",
        ),
        #[cfg(feature = "search")]
        (&[b"FT.CONFIG", b"GET", b"*"], true, b""),
    ];
    for &(arguments, expected, response) in cases {
        let (accepted, reply) = validate(arguments);
        assert_eq!(accepted, expected, "arguments: {arguments:?}");
        assert_eq!(reply, response, "arguments: {arguments:?}");
    }
}

#[test]
fn every_compiled_family_child_keeps_its_declared_arity_boundary() {
    // The rich generated catalog is an independent reference for the compact
    // lookup used by the candidate. Production COMMAND still uses this data.
    let source = include_str!(concat!(env!("OUT_DIR"), "/command_catalog.json"));
    let catalog: BTreeMap<String, Vec<Value>> = serde_json::from_str(source).unwrap();
    let mut checked = 0;
    for (name, row) in &catalog {
        let Some((family, child)) = name.split_once('|') else {
            continue;
        };
        let arity = row[1].as_i64().unwrap();
        let minimum = arity.unsigned_abs() as usize;
        assert!(minimum >= 2, "unexpected family arity: {name}");
        let mut lengths = vec![2, minimum.saturating_sub(1), minimum, minimum + 1];
        lengths.sort_unstable();
        lengths.dedup();
        for len in lengths.into_iter().filter(|len| *len >= 2) {
            for upper in [false, true] {
                let mut arguments = vec![b"argument".to_vec(); len];
                arguments[0] = if upper {
                    family.to_ascii_uppercase()
                } else {
                    family.to_owned()
                }
                .into_bytes();
                arguments[1] = if upper {
                    child.to_ascii_uppercase()
                } else {
                    child.to_owned()
                }
                .into_bytes();
                let references: Vec<_> = arguments.iter().map(Vec::as_slice).collect();
                let (accepted, reply) = validate(&references);
                let expected = if arity > 0 {
                    len == minimum
                } else {
                    len >= minimum
                };
                assert_eq!(accepted, expected, "{name}, argc={len}, upper={upper}");
                if expected {
                    assert!(
                        reply.is_empty(),
                        "successful validation emitted a reply for {name}"
                    );
                } else {
                    let display = if name.starts_with("ft.") || name.starts_with("_ft.") {
                        name.to_ascii_uppercase()
                    } else {
                        name.to_ascii_lowercase()
                    };
                    assert_eq!(
                        reply,
                        format!("-ERR wrong number of arguments for '{display}' command\r\n")
                            .as_bytes()
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(
        checked > 0,
        "the compiled catalog must contain family commands"
    );
}
