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
        Self::compile_bounded(pattern, nocase, 32 << 20)
    }

    pub fn compile_bounded(pattern: &[u8], nocase: bool, max_nfa_bytes: usize) -> io::Result<Self> {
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
                        .nfa_size_limit(Some(max_nfa_bytes)),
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
                            .nfa_size_limit(Some(max_nfa_bytes)),
                    )
                    .build_from_hir(&parsed.hir)
                    .map_err(|_| invalid("Out of memory"))?,
            )
        };
        Ok(Self(engine))
    }

    /// Conservative upper bound for a single byte-membership query; the
    /// assertion engine visits each state at most once per input position.
    pub fn state_work(&self) -> usize {
        match &self.0 {
            Engine::Fast(regex) => regex.memory_usage().max(1),
            Engine::Assertions { nfa, .. } => nfa.states().len().max(1),
        }
    }
    pub fn memory_usage(&self) -> usize {
        match &self.0 {
            Engine::Fast(regex) => regex.memory_usage(),
            Engine::Assertions { nfa, .. } => nfa
                .memory_usage()
                .saturating_add(nfa.states().len().saturating_mul(16)),
        }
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
#[path = "../tests/unit/lib.rs"]
mod tests;
