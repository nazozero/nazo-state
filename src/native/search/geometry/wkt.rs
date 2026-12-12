use super::{Kind, P, validate_polygon};
use geo::{LineString, Polygon};

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<&'a str>,
    at: usize,
}
impl Parser<'_> {
    fn sample(&self) -> String {
        String::from_utf8_lossy(&self.source.as_bytes()[..self.source.len().min(100)]).into_owned()
    }
    fn error(&self, message: &str) -> String {
        match self.tokens.get(self.at) {
            Some(token) => format!("{message} at '{token}' in '{}'", self.sample()),
            None => format!("{message} in '{}'", self.sample()),
        }
    }
    fn general_error(&self, message: &str) -> String {
        format!("{message}' in ({})", self.sample())
    }
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).copied()
    }
    fn expect(&mut self, expected: &str) -> Result<(), String> {
        if self.peek() != Some(expected) {
            return Err(self.error(&format!("Expected '{expected}'")));
        }
        self.at += 1;
        Ok(())
    }
    fn point(&mut self) -> Result<P, String> {
        let mut coordinates = [0.; 2];
        for coordinate in &mut coordinates {
            if let Some(token) = self.peek().filter(|token| !matches!(*token, "," | ")")) {
                let parsed = token.parse::<f64>().ok().filter(|number| {
                    number.is_finite() || {
                        let value = token.trim_start_matches(['+', '-']);
                        value.eq_ignore_ascii_case("inf")
                            || value.eq_ignore_ascii_case("infinity")
                            || value.eq_ignore_ascii_case("nan")
                    }
                });
                *coordinate = parsed.ok_or_else(|| {
                    self.error(
                        "bad lexical cast: source type value could not be interpreted as target",
                    )
                })?;
                self.at += 1;
            }
        }
        Ok(P {
            x: coordinates[0],
            y: coordinates[1],
        })
    }
    fn ring(&mut self) -> Result<LineString<f64>, String> {
        self.expect("(")?;
        let mut points = Vec::new();
        while self.peek().is_some_and(|token| token != ")") {
            points.push(self.point()?);
            if self.peek() != Some(",") {
                break;
            }
            self.at += 1;
        }
        self.expect(")")?;
        let mut ring = LineString::new(points);
        ring.close();
        Ok(ring)
    }
}

pub(super) fn parse(text: &str, geographic: bool) -> Result<Kind, String> {
    let point = if text.starts_with("POI") {
        true
    } else if text.starts_with("POL") {
        false
    } else {
        return Err("unknown geometry type".into());
    };
    let mut tokens = Vec::new();
    let mut start = 0;
    for (at, character) in text.char_indices() {
        let whitespace = matches!(character, ' ' | '\n' | '\r' | '\t');
        if whitespace || matches!(character, ',' | '(' | ')') {
            if start < at {
                tokens.push(&text[start..at]);
            }
            if !whitespace {
                tokens.push(&text[at..at + 1]);
            }
            start = at + character.len_utf8();
        }
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    let mut parser = Parser {
        source: text,
        tokens,
        at: 0,
    };
    let name = if point { "POINT" } else { "POLYGON" };
    if parser
        .peek()
        .is_none_or(|token| !token.eq_ignore_ascii_case(name))
    {
        return Err(parser.general_error(&format!("Should start with '{name}'")));
    }
    parser.at += 1;
    let (mut empty, mut three_dimensions) = (false, false);
    while let Some(token) = parser.peek() {
        if token.eq_ignore_ascii_case("EMPTY") {
            empty = true;
        } else if token.eq_ignore_ascii_case("Z")
            || token.eq_ignore_ascii_case("ZM")
            || token.eq_ignore_ascii_case("MZ")
        {
            three_dimensions = true;
        } else if !token.eq_ignore_ascii_case("M") {
            break;
        }
        parser.at += 1;
    }
    if three_dimensions {
        return Err(parser.general_error("Z only allowed for 3 or more dimensions"));
    }
    let shape = if point {
        if empty {
            Kind::Empty
        } else {
            parser.expect("(")?;
            let value = parser.point()?;
            parser.expect(")")?;
            if !value.x.is_finite() || !value.y.is_finite() {
                return Err(
                    "invalid geometry: Geometry has point(s) with invalid coordinate(s)".into(),
                );
            }
            Kind::Point(value)
        }
    } else {
        let mut rings = Vec::new();
        if !empty {
            parser.expect("(")?;
            while parser.peek().is_some_and(|token| token != ")") {
                rings.push(parser.ring()?);
                if parser.peek() != Some(",") {
                    break;
                }
                parser.at += 1;
            }
            parser.expect(")")?;
        }
        if rings.is_empty() {
            return Err("invalid geometry: Geometry has too few points".into());
        }
        let outer = rings.remove(0);
        let mut polygon = Polygon::new(outer, rings);
        validate_polygon(&mut polygon, geographic)?;
        Kind::Polygon(polygon)
    };
    if parser.peek().is_some() {
        return Err(parser.error("Too many tokens"));
    }
    Ok(shape)
}
