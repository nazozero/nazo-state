//! Filter logic shares the computed-expression evaluator, while retaining
//! existence tests and the distinct scalar/structured comparison contracts.
use super::{Context, EvalCache, Expr, Number, Term, Value};
use std::{cmp::Ordering, io};

#[derive(Clone, Copy)]
pub(in crate::native::json) enum Compare {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    In,
    NotIn,
    Subset,
    Any,
    None,
    Size,
    Empty,
    Regex,
}

pub(in crate::native::json) enum Predicate {
    Test(Expr),
    Compare(Compare, Expr, Expr),
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

pub(in crate::native::json) struct Evaluator<'a, 's> {
    root: &'a Value,
    types: &'s std::collections::HashMap<usize, super::typed::Kind>,
    cache: EvalCache<'a>,
}
impl<'a, 's> Evaluator<'a, 's> {
    pub(in crate::native::json) fn new(
        root: &'a Value,
        types: &'s std::collections::HashMap<usize, super::typed::Kind>,
    ) -> Self {
        Self {
            root,
            types,
            cache: EvalCache::default(),
        }
    }
    pub(in crate::native::json) fn matches(
        &self,
        predicate: &Predicate,
        current: &'a Value,
    ) -> io::Result<bool> {
        predicate.eval(&Context {
            root: self.root,
            current,
            types: self.types,
            cache: &self.cache,
        })
    }
}

impl Predicate {
    fn eval(&self, context: &Context<'_, '_>) -> io::Result<bool> {
        Ok(match self {
            Self::Not(inner) => !inner.eval(context)?,
            Self::And(left, right) => left.eval(context)? && right.eval(context)?,
            Self::Or(left, right) => left.eval(context)? || right.eval(context)?,
            Self::Test(expression) => match expression.eval(context)? {
                Term::Missing => false,
                Term::Scalar(Value::Bool(value)) => value,
                Term::Results(values) => !values.is_empty(),
                _ => true,
            },
            Self::Compare(operator, left, right) => {
                let (left, right) = (left.eval(context)?, right.eval(context)?);
                match operator {
                    Compare::Eq => equal(&left, &right, context),
                    Compare::Ne => !equal(&left, &right, context),
                    Compare::Gt => ordered(&left, &right, Ordering::is_gt),
                    Compare::Ge => ordered(&left, &right, |order| order.is_ge()),
                    Compare::Lt => ordered(&left, &right, Ordering::is_lt),
                    Compare::Le => ordered(&left, &right, |order| order.is_le()),
                    Compare::In => member(&left, &right),
                    Compare::NotIn => !member(&left, &right),
                    Compare::Subset => left.relation(&right, true),
                    Compare::Any => left.relation(&right, false),
                    Compare::None => !left.relation(&right, false),
                    Compare::Size => size(&left, &right, false),
                    Compare::Empty => size(&left, &right, true),
                    Compare::Regex => matches!(
                        super::function("search", vec![left, right], context)?,
                        Term::Scalar(Value::Bool(true))
                    ),
                }
            }
        })
    }
}

#[derive(Clone, Copy)]
enum Atom<'a> {
    Number(Number),
    Scalar(&'a Value),
    Node(&'a Value),
    Structured(&'a Value),
}
impl<'a> Atom<'a> {
    fn literal(value: &'a Value) -> Self {
        if matches!(value, Value::Array(_) | Value::Object(_)) {
            Self::Structured(value)
        } else {
            Self::Scalar(value)
        }
    }
    fn value(self) -> Option<&'a Value> {
        match self {
            Self::Number(_) => None,
            Self::Scalar(v) | Self::Node(v) | Self::Structured(v) => Some(v),
        }
    }
    fn number(self) -> Option<Number> {
        match self {
            Self::Number(n) => Some(n),
            _ => self.value().and_then(Number::of),
        }
    }
    fn cmp(self, other: Atom<'_>) -> Option<Ordering> {
        // Indexed synthesized values retain the Literal category. Arithmetic
        // can read their numbers, but direct ordering does not coerce them.
        if matches!(self, Atom::Structured(_)) || matches!(other, Atom::Structured(_)) {
            return None;
        }
        if let (Some(a), Some(b)) = (self.number(), other.number()) {
            return Some(match (a, b) {
                (Number::Integer(a), Number::Integer(b)) => a.cmp(&b),
                _ => {
                    let (a, b) = (a.float(), b.float());
                    if a > b {
                        Ordering::Greater
                    } else if a < b {
                        Ordering::Less
                    } else {
                        Ordering::Equal
                    }
                }
            });
        }
        match (self.value()?, other.value()?) {
            (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            (Value::Null, Value::Null) => Some(Ordering::Equal),
            _ => None,
        }
    }
    fn equal(self, other: Atom<'_>, context: &Context<'_, '_>) -> bool {
        match (self, other) {
            (Atom::Node(a), Atom::Node(b)) => {
                // Redis exposes the equality category of typed-array element
                // references: owned elements do not equal borrowed fields.
                context.cache.owned(context.root, context.types, a)
                    == context.cache.owned(context.root, context.types, b)
                    && context.node_equal(a, b)
            }
            (Atom::Node(a), Atom::Structured(b))
            | (Atom::Structured(a), Atom::Node(b))
            | (Atom::Structured(a), Atom::Structured(b)) => a == b,
            _ => self.cmp(other) == Some(Ordering::Equal),
        }
    }
    fn member(self, other: &Value) -> bool {
        if self.number().is_some() && Number::of(other).is_some() {
            Atom::Number(self.number().unwrap()).cmp(Atom::Scalar(other)) == Some(Ordering::Equal)
        } else {
            self.value().is_some_and(|value| value == other)
        }
    }
}

fn any_atom(term: &Term<'_>, mut predicate: impl FnMut(Atom<'_>) -> bool) -> bool {
    match term {
        Term::Missing => false,
        Term::Numeric(n) => predicate(Atom::Number(*n)),
        Term::Scalar(value) => predicate(Atom::Scalar(value)),
        Term::Literal(value) => predicate(Atom::Structured(value)),
        Term::Node(value) => predicate(Atom::Node(value)),
        Term::Nodes(values) => values.iter().any(|value| predicate(Atom::Node(value))),
        Term::Results(values) => values.iter().any(|value| predicate(Atom::literal(value))),
    }
}
fn equal(left: &Term<'_>, right: &Term<'_>, context: &Context<'_, '_>) -> bool {
    any_atom(left, |a| any_atom(right, |b| a.equal(b, context)))
}
fn ordered(left: &Term<'_>, right: &Term<'_>, predicate: impl Fn(Ordering) -> bool) -> bool {
    any_atom(left, |a| {
        any_atom(right, |b| a.cmp(b).is_some_and(&predicate))
    })
}
fn member(left: &Term<'_>, right: &Term<'_>) -> bool {
    right.sequence().is_some_and(|values| match left {
        Term::Results(_) | Term::Missing => false,
        Term::Nodes(nodes) => nodes
            .iter()
            .any(|node| values.iter().any(|candidate| *node == candidate)),
        _ => any_atom(left, |value| {
            values.iter().any(|candidate| value.member(candidate))
        }),
    })
}

fn size(left: &Term<'_>, right: &Term<'_>, empty: bool) -> bool {
    if let Term::Nodes(values) = left {
        return values
            .iter()
            .any(|value| size(&Term::Node(value), right, empty));
    }
    if let Term::Nodes(values) = right {
        return values
            .iter()
            .any(|value| size(left, &Term::Node(value), empty));
    }
    let Some(length) = left.length() else {
        return false;
    };
    if empty {
        right
            .value()
            .and_then(Value::as_bool)
            .is_some_and(|want| (length == 0) == want)
    } else {
        right
            .number()
            .and_then(|number| match number {
                Number::Integer(n) => Some(n),
                Number::Float(n) => super::integral(n.trunc()),
            })
            .is_some_and(|n| n >= 0 && n as u64 == length as u64)
    }
}
