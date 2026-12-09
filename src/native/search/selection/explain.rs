use super::{Node, QueryOptions, SearchIndex, Term, TermKind, allows, text};
use std::{collections::BTreeSet, fmt::Write};

pub(super) fn render(index: &SearchIndex, root: &Node<'_>, options: QueryOptions) -> String {
    let mut result = String::new();
    node(&mut result, index, root, options, None, 0);
    result
}
fn display(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}
fn prefix(index: &SearchIndex, scope: Option<&[usize]>) -> String {
    scope.map_or_else(String::new, |fields| {
        format!(
            "@{}:",
            fields
                .iter()
                .map(|&field| display(&index.schema.fields[field].name))
                .collect::<Vec<_>>()
                .join("|")
        )
    })
}
fn line(out: &mut String, depth: usize, text: &str) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    out.push_str(text);
    out.push('\n');
}
fn term(
    out: &mut String,
    index: &SearchIndex,
    term: Term<'_>,
    options: QueryOptions,
    scope: Option<&[usize]>,
    exact: bool,
    depth: usize,
) {
    let prefix = prefix(index, scope);
    let word = text::lowercase(&text::unescape(term.raw));
    let displayed = display(&word);
    match term.kind {
        TermKind::Affix { leading, trailing } => {
            line(
                out,
                depth,
                &format!(
                    "{prefix}{}{{{}{displayed}{}}}",
                    if leading && trailing {
                        "INFIX"
                    } else if leading {
                        "SUFFIX"
                    } else {
                        "PREFIX"
                    },
                    if leading { "*" } else { "" },
                    if trailing { "*" } else { "" }
                ),
            );
            return;
        }
        TermKind::Fuzzy(_) => {
            line(out, depth, &format!("{prefix}FUZZY{{{displayed}}}"));
            return;
        }
        TermKind::Glob => {
            line(out, depth, &format!("{prefix}WILDCARD{{{displayed}}}"));
            return;
        }
        TermKind::Never => {
            line(out, depth, "<empty>");
            return;
        }
        TermKind::Word => {}
    }
    let mut expansions = BTreeSet::new();
    if !exact && !options.verbatim {
        if index.schema.fields.iter().enumerate().any(|(i, field)| {
            allows(scope, i)
                && !field.options.nostem
                && matches!(field.kind, super::FieldKind::Text)
        }) && let Some(stem) = text::stem(&index.stemmer, &word)
        {
            if stem[1..] != word {
                expansions.insert(stem[1..].to_vec());
            }
            expansions.insert(stem);
        }
        if let Some(groups) = index.synonym_groups.get(&word) {
            for &group in groups {
                expansions.insert([b"+@".as_slice(), &index.schema.synonyms[group].0].concat());
            }
        }
    }
    if expansions.is_empty() {
        line(out, depth, &format!("{prefix}{displayed}"));
    } else {
        line(out, depth, &format!("{prefix}UNION {{"));
        line(out, depth + 1, &format!("{prefix}{displayed}"));
        for word in expansions {
            line(
                out,
                depth + 1,
                &format!("{prefix}{}(expanded)", display(&word)),
            );
        }
        line(out, depth, "}");
    }
}
fn node(
    out: &mut String,
    index: &SearchIndex,
    value: &Node<'_>,
    options: QueryOptions,
    scope: Option<&[usize]>,
    depth: usize,
) {
    let scoped = prefix(index, scope);
    match value {
        Node::Ignore | Node::Empty => line(out, depth, "<empty>"),
        Node::All => line(out, depth, "<WILDCARD>"),
        Node::Term(value) => term(out, index, *value, options, scope, false, depth),
        Node::Exact(value) => term(out, index, *value, options, scope, true, depth),
        Node::Phrase(terms) => {
            line(out, depth, &format!("{scoped}EXACT {{"));
            for value in terms {
                term(out, index, *value, options, scope, true, depth + 1);
            }
            line(out, depth, "}");
        }
        Node::Scope(fields, child) => {
            let fields: Vec<_> = fields
                .iter()
                .copied()
                .filter(|&field| allows(scope, field))
                .collect();
            node(out, index, child, options, Some(&fields), depth);
        }
        Node::Numeric { field, lo, hi } => {
            let mut text = String::new();
            write!(
                text,
                "NUMERIC {{{:.6} {} @{} {} {:.6}}}",
                lo.0,
                if lo.1 { "<=" } else { "<" },
                display(&index.schema.fields[*field].name),
                if hi.1 { "<=" } else { "<" },
                hi.0
            )
            .unwrap();
            line(out, depth, &text);
        }
        Node::Tag { field, terms } => {
            line(
                out,
                depth,
                &format!("TAG:@{} {{", display(&index.schema.fields[*field].name)),
            );
            for value in terms {
                term(out, index, *value, options, None, true, depth + 1);
            }
            line(out, depth, "}");
        }
        Node::And(children) | Node::Or(children) => {
            line(
                out,
                depth,
                &format!(
                    "{scoped}{} {{",
                    if matches!(value, Node::And(_)) {
                        "INTERSECT"
                    } else {
                        "UNION"
                    }
                ),
            );
            for child in children {
                node(out, index, child, options, scope, depth + 1);
            }
            line(out, depth, "}");
        }
        Node::Not(child) | Node::Optional(child) => {
            line(
                out,
                depth,
                &format!(
                    "{scoped}{}{{",
                    if matches!(value, Node::Not(_)) {
                        "NOT"
                    } else {
                        "OPTIONAL"
                    }
                ),
            );
            node(out, index, child, options, scope, depth + 1);
            line(out, depth, "}");
        }
    }
}
