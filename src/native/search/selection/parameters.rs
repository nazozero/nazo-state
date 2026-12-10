//! Parameter values enter typed grammar positions, never the query lexer.
//! Keep source validation separate from binding so a later syntax error can
//! precede a missing parameter, as it does for an entirely parsed query.
use super::{Term, TermKind, TermSource, invalid, lexer};
use crate::native::search::QueryParameters;
use std::io;

pub(super) fn get<'a>(
    parameters: Option<&QueryParameters<'a>>,
    name: &[u8],
) -> io::Result<&'a [u8]> {
    parameters
        .and_then(|parameters| parameters.get(name).copied())
        .ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARAM_NOT_FOUND Parameter not found `{}`",
                String::from_utf8_lossy(name)
            ))
        })
}

pub(super) fn string(raw: &[u8]) -> &[u8] {
    &raw[..raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len())]
}

pub(super) fn term<'a>(
    mut term: Term<'a>,
    parameters: Option<&QueryParameters<'a>>,
    tag: bool,
) -> io::Result<Term<'a>> {
    if matches!(term.source, TermSource::Parameter) {
        term.raw = string(get(parameters, term.raw)?);
        term.source = if term.kind == TermKind::Glob {
            TermSource::Wildcard
        } else if !tag && term.kind == TermKind::Word && number(term.raw).is_some() {
            // Parameter TEXT tokens are normalized, then numeric values are
            // kept verbatim by the expander. They still are one literal word.
            TermSource::ParameterNumber
        } else {
            TermSource::Literal
        };
    }
    Ok(term)
}

#[derive(Clone, Copy)]
pub(super) enum Number<'a> {
    Literal(f64),
    Parameter { name: &'a [u8], negative: bool },
}

impl<'a> Number<'a> {
    pub(super) fn parse(raw: &'a [u8], dialect: u8) -> Option<Self> {
        let raw = raw.trim_ascii_start();
        let (unsigned, negative) = if let Some(raw) = raw.strip_prefix(b"-") {
            (raw.trim_ascii_start(), true)
        } else {
            (
                raw.strip_prefix(b"+").unwrap_or(raw).trim_ascii_start(),
                false,
            )
        };
        if dialect >= 2
            && let Some(name) = unsigned.strip_prefix(b"$")
            && !name.is_empty()
            && lexer::term_end(name, 0) == name.len()
        {
            return Some(Self::Parameter { name, negative });
        }
        std::str::from_utf8(unsigned)
            .ok()
            .and_then(|raw| raw.parse::<f64>().ok())
            .filter(|value| !value.is_nan())
            .map(|value| Self::Literal(if negative { -value } else { value }))
    }

    pub(super) fn resolve(self, parameters: Option<&QueryParameters<'_>>) -> io::Result<f64> {
        match self {
            Self::Literal(value) => Ok(value),
            Self::Parameter { name, negative } => {
                let raw = string(get(parameters, name)?);
                let value = number(raw).ok_or_else(|| {
                    invalid(format!(
                        "SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value ({}) for parameter `{}`",
                        String::from_utf8_lossy(raw),
                        String::from_utf8_lossy(name)
                    ))
                })?;
                Ok(if negative { -value } else { value })
            }
        }
    }

    pub(super) fn range(
        self,
        parameters: Option<&QueryParameters<'_>>,
        lower: bool,
    ) -> io::Result<f64> {
        match self {
            Self::Literal(value) => Ok(value),
            Self::Parameter { name, negative } => {
                let raw = string(get(parameters, name)?);
                // Range binding uses the range reader, whose accepted input
                // differs from a general numeric parameter. An exclusive
                // marker in its value is consumed, but exclusivity belongs to
                // the source grammar's '(' token.
                let parsed = raw.strip_prefix(b"(").unwrap_or(raw);
                let value = if parsed.is_empty() {
                    Some(0.)
                } else {
                    number(parsed)
                }
                .map(|value| {
                    if negative && value != 0. {
                        -value
                    } else {
                        value
                    }
                });
                value
                    .filter(|value| {
                        *value
                            != if lower {
                                f64::INFINITY
                            } else {
                                f64::NEG_INFINITY
                            }
                    })
                    .ok_or_else(|| {
                        invalid(format!(
                            "SEARCH_PARSE_ARGS Bad {} range: {}",
                            if lower { "lower" } else { "upper" },
                            String::from_utf8_lossy(raw)
                        ))
                    })
            }
        }
    }
}

fn number(raw: &[u8]) -> Option<f64> {
    std::str::from_utf8(string(raw).trim_ascii_start())
        .ok()
        .and_then(|raw| raw.parse::<f64>().ok())
}
