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
    weight: Option<f64>,
) {
    let prefix = prefix(index, scope);
    if term.raw.is_empty() {
        line(out, depth, &format!("{prefix}\"\""));
        return;
    }
    let word = text::lowercase(&text::unescape(term.raw));
    let displayed = display(&word);
    let weight = weight
        .filter(|weight| *weight != 1.)
        .map(|weight| {
            format!(
                " => {{$weight: {};}}",
                crate::native::format_float(weight).as_str()
            )
        })
        .unwrap_or_default();
    match term.kind {
        TermKind::Affix { leading, trailing } => {
            let displayed = display(&text::unescape(term.raw));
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
        if options.phonetic != Some(false)
            && index
                .schema
                .fields
                .iter()
                .enumerate()
                .any(|(field, definition)| allows(scope, field) && definition.options.phonetic)
            && let Some(phonetic) = text::phonetic(&word)
        {
            expansions.insert(phonetic);
        }
        if index.schema.fields.iter().enumerate().any(|(i, field)| {
            allows(scope, i)
                && !field.options.nostem
                && matches!(field.kind, super::FieldKind::Text)
        }) && let Some(stem) = text::stem(&options.language.unwrap_or(index.stemmer), &word)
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
        line(out, depth, &format!("{prefix}{displayed}{weight}"));
    } else {
        line(out, depth, &format!("{prefix}UNION {{"));
        line(out, depth + 1, &format!("{prefix}{displayed}{weight}"));
        for word in expansions
            .iter()
            .filter(|word| word.starts_with(b"<"))
            .chain(expansions.iter().filter(|word| !word.starts_with(b"<")))
        {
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
        Node::EmptyText => line(out, depth, &format!("{scoped}\"\"")),
        Node::Missing(field) => line(
            out,
            depth,
            &format!(
                "ISMISSING{{{}}}",
                display(&index.schema.fields[*field].name)
            ),
        ),
        Node::All => line(out, depth, "<WILDCARD>"),
        Node::Term(value) => term(out, index, *value, options, scope, false, depth, None),
        Node::Exact(value) => term(out, index, *value, options, scope, true, depth, None),
        Node::Attributes(attributes, child) => {
            attributed(out, index, attributes, child, options, scope, depth)
        }
        Node::Phrase(terms) => {
            line(out, depth, &format!("{scoped}EXACT {{"));
            for value in terms {
                term(out, index, *value, options, scope, true, depth + 1, None);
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
        Node::Geo {
            field,
            center,
            radius,
            unit,
        } => {
            line(
                out,
                depth,
                &format!(
                    "GEO {}:{{{:.6},{:.6} --> {:.6} {unit}}}",
                    display(&index.schema.fields[*field].name),
                    center.longitude,
                    center.latitude,
                    radius
                ),
            );
        }
        Node::Tag { field, terms } => {
            line(
                out,
                depth,
                &format!("TAG:@{} {{", display(&index.schema.fields[*field].name)),
            );
            for value in terms {
                term(out, index, *value, options, None, true, depth + 1, None);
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

fn attributed(
    out: &mut String,
    index: &SearchIndex,
    attributes: &super::Attributes,
    child: &Node<'_>,
    mut options: QueryOptions,
    scope: Option<&[usize]>,
    depth: usize,
) {
    if let Some(slop) = attributes.slop {
        options.slop = slop;
    }
    if let Some(in_order) = attributes.in_order {
        options.in_order = in_order;
    }
    if let Some(phonetic) = attributes.phonetic
        && matches!(child, Node::Term(_) | Node::Exact(_))
    {
        options.phonetic = Some(phonetic);
    }
    match child {
        Node::Scope(fields, child) => {
            let fields: Vec<_> = fields
                .iter()
                .copied()
                .filter(|&field| allows(scope, field))
                .collect();
            attributed(out, index, attributes, child, options, Some(&fields), depth);
            return;
        }
        Node::Term(value) | Node::Exact(value) if value.kind == TermKind::Word => {
            term(
                out,
                index,
                *value,
                options,
                scope,
                matches!(child, Node::Exact(_)),
                depth,
                attributes.weight,
            );
            return;
        }
        _ => {}
    }
    node(out, index, child, options, scope, depth);
    let mut suffix = String::new();
    if matches!(child, Node::And(_) | Node::Or(_) | Node::Phrase(_))
        && (attributes.slop.is_some_and(|slop| slop.is_some()) || attributes.in_order == Some(true))
    {
        write!(
            suffix,
            "$slop: {}; $inorder: {}; ",
            options.slop.map_or(-1i128, |slop| slop as i128),
            options.in_order
        )
        .unwrap();
    }
    if let Some(weight) = attributes.weight.filter(|weight| *weight != 1.) {
        write!(
            suffix,
            "$weight: {}; ",
            crate::native::format_float(weight).as_str()
        )
        .unwrap();
    }
    if !suffix.is_empty() {
        out.pop();
        write!(out, " => {{ {suffix}}}\n").unwrap();
    }
}
