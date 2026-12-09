//! Read-only JSON expressions. Path operands borrow the stored document; only
//! literals and synthesized results are owned. Ordinary paths bypass this parser.
use super::{DocumentPath, Value, invalid, typed};
use std::{collections::HashMap, io};
mod parser;
pub(super) use parser::{looks_computed, modern, parse};

pub(super) const READ_ONLY: &str =
    "ERR computed/projection expressions are only supported by JSON.GET/JSON.MGET/JSON.RESP";

pub(super) enum Expr {
    Path(DocumentPath),
    Literal(Value),
    Unary(bool, Box<Expr>),
    Binary(u8, Box<Expr>, Box<Expr>),
    Function(String, Vec<Expr>),
}

#[derive(Clone, Copy)]
enum Number {
    Integer(i64),
    Float(f64),
}
impl Number {
    fn of(value: &Value) -> Option<Self> {
        value
            .as_i64()
            .map(Self::Integer)
            .or_else(|| value.as_f64().map(Self::Float))
    }
    fn float(self) -> f64 {
        match self {
            Self::Integer(n) => n as f64,
            Self::Float(n) => n,
        }
    }
    fn value(self) -> Option<Value> {
        match self {
            Self::Integer(n) => Some(Value::from(n)),
            Self::Float(n) => serde_json::Number::from_f64(n).map(Value::Number),
        }
    }
}

enum Term<'a> {
    Missing,
    Numeric(Number),
    Scalar(Value),
    Literal(Value),
    Node(&'a Value),
    Nodes(Vec<&'a Value>),
    Results(Vec<Value>),
}
enum Sequence<'a> {
    Values(&'a [Value]),
    Nodes(&'a [&'a Value]),
}
impl Sequence<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Values(values) => values.len(),
            Self::Nodes(values) => values.len(),
        }
    }
    fn at(&self, index: usize) -> &Value {
        match self {
            Self::Values(values) => &values[index],
            Self::Nodes(values) => values[index],
        }
    }
    fn iter(&self) -> impl Iterator<Item = &Value> {
        (0..self.len()).map(|index| self.at(index))
    }
}
impl<'a> Term<'a> {
    fn value(&self) -> Option<&Value> {
        match self {
            Self::Node(value) => Some(value),
            Self::Literal(value) | Self::Scalar(value) => Some(value),
            _ => None,
        }
    }
    fn literal(value: Value) -> Self {
        match value {
            Value::Number(_) => Self::Numeric(Number::of(&value).unwrap()),
            Value::Array(_) | Value::Object(_) => Self::Literal(value),
            _ => Self::Scalar(value),
        }
    }
    fn number(&self) -> Option<Number> {
        match self {
            Self::Numeric(number) => Some(*number),
            _ => self.value().and_then(Number::of),
        }
    }
    fn string(&self) -> Option<&str> {
        self.value().and_then(Value::as_str)
    }
    fn length(&self) -> Option<usize> {
        match self {
            Self::Results(values) => Some(values.len()),
            _ => match self.value()? {
                Value::String(s) => Some(s.chars().count()),
                Value::Array(values) => Some(values.len()),
                Value::Object(values) => Some(values.len()),
                _ => None,
            },
        }
    }
    fn sequence(&self) -> Option<Sequence<'_>> {
        match self {
            Self::Node(Value::Array(values)) | Self::Literal(Value::Array(values)) => {
                Some(Sequence::Values(values))
            }
            Self::Nodes(values) => Some(Sequence::Nodes(values)),
            Self::Results(values) => Some(Sequence::Values(values)),
            _ => None,
        }
    }
    fn index(self, index: i64) -> Self {
        let resolve = |len: usize| {
            let index = if index < 0 { index + len as i64 } else { index };
            usize::try_from(index).ok().filter(|index| *index < len)
        };
        match self {
            Self::Node(Value::Array(values)) => {
                resolve(values.len()).map_or(Self::Missing, |index| Self::Node(&values[index]))
            }
            Self::Literal(Value::Array(mut values)) | Self::Results(mut values) => {
                resolve(values.len()).map_or(Self::Missing, |index| {
                    Self::Literal(values.swap_remove(index))
                })
            }
            Self::Nodes(mut values) => resolve(values.len())
                .map_or(Self::Missing, |index| Self::Node(values.swap_remove(index))),
            _ => Self::Missing,
        }
    }
    fn relation(&self, other: &Self, all: bool) -> bool {
        if let Self::Nodes(values) = self {
            return values
                .iter()
                .any(|value| Self::Node(value).relation(other, all));
        }
        let Some(left) = self.sequence() else {
            return false;
        };
        let member = |value: &Value| {
            other
                .sequence()
                .is_some_and(|right| right.iter().any(|candidate| equal_values(value, candidate)))
        };
        if all {
            left.iter().all(member)
        } else {
            left.iter().any(member)
        }
    }
}

fn equal_values(left: &Value, right: &Value) -> bool {
    match (Number::of(left), Number::of(right)) {
        (Some(Number::Integer(a)), Some(Number::Integer(b))) => a == b,
        (Some(a), Some(b)) => a.float() == b.float(),
        _ => match (left, right) {
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal_values(a, b))
            }
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len()
                    && a.iter().all(|(key, value)| {
                        b.get(key).is_some_and(|other| equal_values(value, other))
                    })
            }
            _ => left == right,
        },
    }
}

struct Context<'a> {
    root: &'a Value,
    types: &'a HashMap<usize, typed::Kind>,
}
impl Context<'_> {
    fn node(&self, value: &Value) -> io::Result<Value> {
        serde_json::to_value(typed::Rendered {
            value,
            types: self.types,
        })
        .map_err(super::json_error)
    }
    fn outputs(&self, result: Term<'_>) -> io::Result<Vec<Value>> {
        Ok(match result {
            Term::Missing => Vec::new(),
            Term::Numeric(n) => n.value().into_iter().collect(),
            Term::Scalar(v) | Term::Literal(v) => vec![v],
            Term::Node(value) => vec![self.node(value)?],
            Term::Nodes(values) => vec![Value::Array(
                values
                    .into_iter()
                    .map(|value| self.node(value))
                    .collect::<io::Result<_>>()?,
            )],
            Term::Results(values) => values,
        })
    }
}

impl Expr {
    pub(super) fn outputs(
        &self,
        root: &Value,
        types: &HashMap<usize, typed::Kind>,
    ) -> io::Result<Vec<Value>> {
        let context = Context { root, types };
        context.outputs(self.eval(&context)?)
    }
    fn eval<'a>(&self, context: &Context<'a>) -> io::Result<Term<'a>> {
        Ok(match self {
            Self::Path(path) => {
                let mut values = path.matches(context.root)?;
                match values.len() {
                    0 => Term::Missing,
                    1 => Term::Node(values.pop().unwrap()),
                    _ => Term::Nodes(values),
                }
            }
            Self::Literal(value) => Term::literal(value.clone()),
            Self::Unary(negative, inner) => match inner.eval(context)?.number() {
                Some(number) if !negative => Term::Numeric(number),
                Some(Number::Integer(number)) => Term::Numeric(
                    number
                        .checked_neg()
                        .map_or_else(|| Number::Float(-(number as f64)), Number::Integer),
                ),
                Some(Number::Float(number)) => Term::Numeric(Number::Float(-number)),
                None => Term::Missing,
            },
            Self::Binary(operator, left, right) => {
                let left = left.eval(context)?.number();
                let right = right.eval(context)?.number();
                match (left, right) {
                    (Some(a), Some(b)) => arithmetic(*operator, a, b),
                    _ => Term::Missing,
                }
            }
            Self::Function(name, args) => {
                let args = args
                    .iter()
                    .map(|arg| arg.eval(context))
                    .collect::<io::Result<Vec<_>>>()?;
                function(name, args, context)?
            }
        })
    }
}

fn arithmetic(operator: u8, a: Number, b: Number) -> Term<'static> {
    if let (Number::Integer(x), Number::Integer(y)) = (a, b) {
        let exact = match operator {
            b'+' => x.checked_add(y),
            b'-' => x.checked_sub(y),
            b'*' => x.checked_mul(y),
            b'%' => return x.checked_rem(y).map_or(Term::Missing, integer),
            _ => None,
        };
        if let Some(value) = exact {
            return integer(value);
        }
    }
    let (a, b) = (a.float(), b.float());
    let value = match operator {
        b'+' => a + b,
        b'-' => a - b,
        b'*' => a * b,
        b'/' if b != 0.0 => a / b,
        b'%' if b != 0.0 => a % b,
        _ => return Term::Missing,
    };
    Term::Numeric(Number::Float(value))
}
fn integer(value: i64) -> Term<'static> {
    Term::Numeric(Number::Integer(value))
}
fn integral(value: f64) -> Option<i64> {
    (value >= i64::MIN as f64 && value < -(i64::MIN as f64)).then_some(value as i64)
}

fn function<'a>(
    name: &str,
    mut args: Vec<Term<'a>>,
    context: &Context<'a>,
) -> io::Result<Term<'a>> {
    let arity = match name {
        "concat" => !args.is_empty(),
        "index" | "append" | "subsetof" | "anyof" | "noneof" => args.len() == 2,
        "length" | "count" | "value" | "ceiling" | "floor" | "abs" | "sum" | "min" | "max"
        | "avg" | "stddev" | "first" | "last" | "keys" => args.len() == 1,
        _ => true,
    };
    if !arity {
        return Ok(Term::Missing);
    }
    Ok(match name {
        "length" => args[0]
            .length()
            .map_or(Term::Missing, |n| integer(n as i64)),
        "count" => integer(match &args[0] {
            Term::Missing => 0,
            Term::Nodes(values) => values.len() as i64,
            Term::Results(values) => values.len() as i64,
            _ => 1,
        }),
        "value" => match args.pop().unwrap() {
            value @ Term::Node(_) => value,
            Term::Nodes(mut values) if values.len() == 1 => Term::Node(values.pop().unwrap()),
            Term::Results(mut values) if values.len() == 1 => Term::Literal(values.pop().unwrap()),
            _ => Term::Missing,
        },
        "ceiling" | "floor" => match args[0].number() {
            Some(Number::Integer(n)) => integer(n),
            Some(Number::Float(n)) => integral(if name == "floor" { n.floor() } else { n.ceil() })
                .map_or(Term::Missing, integer),
            None => Term::Missing,
        },
        "abs" => match args[0].number() {
            Some(Number::Integer(n)) => n.checked_abs().map_or(Term::Missing, integer),
            Some(Number::Float(n)) => Term::Numeric(Number::Float(n.abs())),
            None => Term::Missing,
        },
        "concat" => {
            let mut text = String::new();
            for arg in &args {
                let Some(value) = arg.string() else {
                    return Ok(Term::Missing);
                };
                if text.len().saturating_add(value.len()) > super::MAX_JSON_BYTES {
                    return Err(invalid("ERR JSON output exceeds limit"));
                }
                text.push_str(value);
            }
            Term::Scalar(Value::String(text))
        }
        "sum" | "min" | "max" | "avg" | "stddev" => {
            let Some(values) = args[0].sequence().filter(|values| values.len() != 0) else {
                return Ok(Term::Missing);
            };
            let (mut sum, mut low, mut high) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
            for value in values.iter() {
                let Some(number) = Number::of(value) else {
                    return Ok(Term::Missing);
                };
                let value = number.float();
                sum += value;
                low = low.min(value);
                high = high.max(value);
            }
            let mean = sum / values.len() as f64;
            let value = match name {
                "sum" => sum,
                "min" => low,
                "max" => high,
                "avg" => mean,
                _ => (values
                    .iter()
                    .map(|v| (Number::of(v).unwrap().float() - mean).powi(2))
                    .sum::<f64>()
                    / values.len() as f64)
                    .sqrt(),
            };
            Term::Numeric(Number::Float(value))
        }
        "first" => args.pop().unwrap().index(0),
        "last" => args.pop().unwrap().index(-1),
        "index" => {
            let index = args
                .pop()
                .unwrap()
                .number()
                .and_then(|number| match number {
                    Number::Integer(n) => Some(n),
                    Number::Float(n) => integral(n.trunc()),
                });
            index.map_or(Term::Missing, |index| args.pop().unwrap().index(index))
        }
        "keys" => {
            let mut keys = Vec::new();
            let mut append = |value: &Value| {
                if let Value::Object(map) = value {
                    keys.extend(map.keys().cloned().map(Value::String));
                }
            };
            match &args[0] {
                value if value.value().is_some_and(Value::is_object) => {
                    append(value.value().unwrap())
                }
                Term::Nodes(values) => values.iter().for_each(|value| append(value)),
                _ => return Ok(Term::Missing),
            }
            Term::Results(keys)
        }
        "append" => {
            let added = match args.pop().unwrap() {
                Term::Missing => return Ok(Term::Missing),
                Term::Results(values) => Value::Array(values),
                other => {
                    let Some(value) = context.outputs(other)?.into_iter().next() else {
                        return Ok(Term::Missing);
                    };
                    value
                }
            };
            let mut values = match args.pop().unwrap() {
                Term::Missing => Vec::new(),
                Term::Results(values) | Term::Literal(Value::Array(values)) => values,
                Term::Node(Value::Array(values)) => values
                    .iter()
                    .map(|v| context.node(v))
                    .collect::<io::Result<_>>()?,
                Term::Nodes(values) => values
                    .into_iter()
                    .map(|v| context.node(v))
                    .collect::<io::Result<_>>()?,
                other => context.outputs(other)?,
            };
            values.push(added);
            Term::Results(values)
        }
        "subsetof" | "anyof" | "noneof" => {
            let related = args[0].relation(&args[1], name == "subsetof");
            Term::Scalar(Value::Bool(if name == "noneof" {
                !related
            } else {
                related
            }))
        }
        "match" | "search" => {
            let matched = args
                .first()
                .and_then(Term::string)
                .zip(args.get(1).and_then(Term::string))
                .is_some_and(|(text, pattern)| {
                    let pattern = if name == "match" {
                        format!("\\A(?:{pattern})\\z")
                    } else {
                        pattern.to_owned()
                    };
                    regex::Regex::new(&pattern).is_ok_and(|regex| regex.is_match(text))
                });
            Term::Scalar(Value::Bool(matched))
        }
        _ => Term::Missing,
    })
}
