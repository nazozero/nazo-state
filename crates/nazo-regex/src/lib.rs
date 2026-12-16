//! Pure Rust byte expressions for Redis-compatible array predicates.
//!
//! The front end parses the observable expression language. Boolean membership
//! needs neither captures nor POSIX longest-match bookkeeping. Rust automata
//! handle matching, with a bounded Thompson simulation for byte/NUL assertions.
#![forbid(unsafe_code)]
mod assertions;
mod syntax;

use regex_automata::{meta::Regex, nfa::thompson};
use std::{cell::RefCell, io};

#[derive(Debug)]
pub struct Expression(Engine);

#[derive(Debug)]
enum Engine {
    Fast(Regex),
    Assertions {
        nfa: thompson::NFA,
        cache: RefCell<assertions::Cache>,
    },
}

impl Expression {
    pub fn compile(pattern: &[u8], nocase: bool) -> io::Result<Self> {
        if pattern.is_empty() {
            return Err(error("ERR regular expression is empty"));
        }
        let parsed = syntax::parse(pattern, nocase)?;
        let engine = if parsed.assertions {
            let nfa = thompson::NFA::compiler()
                .configure(
                    thompson::Config::new()
                        .utf8(false)
                        .which_captures(thompson::WhichCaptures::None)
                        .nfa_size_limit(Some(32 << 20)),
                )
                .build_from_hir(&parsed.hir)
                .map_err(|_| invalid("Out of memory"))?;
            let cache = RefCell::new(assertions::Cache::new(nfa.states().len()));
            Engine::Assertions { nfa, cache }
        } else {
            Engine::Fast(
                Regex::builder()
                    .configure(
                        Regex::config()
                            .utf8_empty(false)
                            .nfa_size_limit(Some(32 << 20)),
                    )
                    .build_from_hir(&parsed.hir)
                    .map_err(|_| invalid("Out of memory"))?,
            )
        };
        Ok(Self(engine))
    }

    pub fn is_match(&self, value: &[u8]) -> io::Result<bool> {
        Ok(match &self.0 {
            Engine::Fast(regex) => regex.is_match(value),
            Engine::Assertions { nfa, cache } => cache.borrow_mut().is_match(nfa, value),
        })
    }
}

fn error(text: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text.into())
}

fn invalid(text: &str) -> io::Error {
    error(format!("ERR invalid regular expression: {text}"))
}

#[cfg(test)]
mod tests {
    use super::Expression;

    #[test]
    fn byte_patterns_and_reference_repetition() {
        for (pattern, text) in [
            (b"*".as_slice(), b"anything".as_slice()),
            (b"\x00.", b"a\x00\xff"),
            (b"[[:alpha:]]+", b"HELLO"),
            (br"\Q[.*\E", b"x[.*x"),
        ] {
            assert!(
                Expression::compile(pattern, true)
                    .unwrap()
                    .is_match(text)
                    .unwrap()
            );
        }
        assert!(
            Expression::compile(br"(a)\1", false)
                .unwrap_err()
                .to_string()
                .ends_with("backreferences are not supported")
        );
        assert!(
            Expression::compile(br"\1", false)
                .unwrap_err()
                .to_string()
                .contains("Invalid back reference")
        );
    }

    #[test]
    fn binary_assertions_and_ascii_classes() {
        for (pattern, text, expected) in [
            (br"a$".as_slice(), b"a\0tail".as_slice(), false),
            (br"a+$", b"a\0tail", true),
            (br"\b!", b"!", true),
            (br"\B!", b"!", false),
            (br"\<!", b"!", false),
            (br"[[:alpha:]]", b"\xff", false),
            (br"(?n)^b$", b"a\nb\nc", false),
        ] {
            assert_eq!(
                Expression::compile(pattern, false)
                    .unwrap()
                    .is_match(text)
                    .unwrap(),
                expected,
                "{pattern:?}"
            );
        }
    }
}
