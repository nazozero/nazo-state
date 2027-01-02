//! Parse the expression language to Rust HIR. Explicit group frames avoid
//! recursive descent on the server thread's stack. Capture values are unneeded.
use super::{error, invalid};
use regex_syntax::hir::{Class, ClassBytes, ClassBytesRange, Hir, HirKind, Look, Repetition};
use std::io;

pub(super) struct Parsed {
    pub hir: Hir,
    pub assertions: bool,
}

#[derive(Clone, Copy, Default)]
struct Flags {
    nocase: bool,
    newline: bool,
    quoted: bool,
    right: bool,
    ungreedy: bool,
}

struct Frame {
    alternatives: Vec<Hir>,
    pieces: Vec<Hir>,
    source_alternatives: Vec<Shape>,
    source_pieces: Vec<Shape>,
    saved: Flags,
}

impl Frame {
    fn new(saved: Flags) -> Self {
        Self {
            alternatives: Vec::new(),
            pieces: Vec::new(),
            source_alternatives: Vec::new(),
            source_pieces: Vec::new(),
            saved,
        }
    }
    fn branch(&mut self) {
        self.alternatives
            .push(Hir::concat(std::mem::take(&mut self.pieces)));
        self.source_alternatives
            .push(Shape::concat(std::mem::take(&mut self.source_pieces)));
    }
    fn push(&mut self, hir: Hir) {
        self.source_pieces.push(Shape::atom(&hir));
        self.pieces.push(hir);
    }
    fn finish(mut self) -> io::Result<(Hir, Shape)> {
        self.branch();
        let mut nullable = false;
        let mut budget = 100_000;
        for alternative in &mut self.alternatives {
            if alternative.properties().minimum_len() == Some(0) {
                if nullable {
                    *alternative = nonempty(alternative, &mut budget)?;
                }
                nullable = true;
            }
        }
        let source = if self.source_alternatives.len() == 1 {
            self.source_alternatives.pop().unwrap()
        } else {
            Shape::Alt(self.source_alternatives)
        };
        Ok((Hir::alternation(self.alternatives), source))
    }
}

pub(super) fn parse(bytes: &[u8], nocase: bool) -> io::Result<Parsed> {
    Parser {
        bytes,
        at: 0,
        flags: Flags {
            nocase,
            ..Flags::default()
        },
        groups: 0,
        backref: None,
        approximate: false,
        assertions: false,
        initial_nocase: nocase,
        literal_allowed: true,
    }
    .run()
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    flags: Flags,
    groups: u32,
    backref: Option<u32>,
    approximate: bool,
    assertions: bool,
    initial_nocase: bool,
    literal_allowed: bool,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }
    fn take(&mut self) -> Option<u8> {
        let value = self.peek()?;
        self.at += 1;
        Some(value)
    }

    fn run(mut self) -> io::Result<Parsed> {
        let mut frames = vec![Frame::new(self.flags)];
        while let Some(byte) = self.peek() {
            if self.flags.quoted {
                if self.bytes[self.at..].starts_with(br"\E") {
                    self.at += 2;
                    self.flags.quoted = false;
                } else {
                    self.at += 1;
                    frames
                        .last_mut()
                        .unwrap()
                        .push(literal(u32::from(byte), self.flags.nocase));
                }
                continue;
            }
            match byte {
                b'|' => {
                    self.at += 1;
                    if frames.last().unwrap().pieces.is_empty()
                        || matches!(self.peek(), None | Some(b')'))
                    {
                        self.literal_allowed = false;
                    }
                    frames.last_mut().unwrap().branch();
                    continue;
                }
                b')' if frames.len() > 1 => {
                    self.at += 1;
                    let frame = frames.pop().unwrap();
                    if frame.pieces.is_empty() {
                        self.literal_allowed = false;
                    }
                    self.flags = frame.saved;
                    let (hir, source) = frame.finish()?;
                    let atom = self.postfix(hir)?;
                    let parent = frames.last_mut().unwrap();
                    parent.pieces.push(atom);
                    parent.source_pieces.push(source);
                    continue;
                }
                b'(' => {
                    self.at += 1;
                    let saved = self.flags;
                    if self.peek() == Some(b'?') {
                        self.at += 1;
                        if !self.extension()? {
                            continue;
                        }
                    } else {
                        self.groups += 1;
                    }
                    frames.push(Frame::new(saved));
                    continue;
                }
                b'\\' if self.bytes[self.at..].starts_with(br"\Q") => {
                    self.at += 2;
                    self.flags.quoted = true;
                    continue;
                }
                _ => {}
            }
            let atom = match byte {
                b'*' | b'+' | b'?' | b'{' => Hir::empty(),
                b'[' => {
                    self.at += 1;
                    self.bracket()?
                }
                b'\\' => {
                    self.at += 1;
                    self.escape()?
                }
                b'.' => {
                    self.at += 1;
                    self.literal_allowed = false;
                    let mut set = [true; 256];
                    if self.flags.newline {
                        set[b'\n' as usize] = false;
                    }
                    class(&set)
                }
                b'^' | b'$' => {
                    self.at += 1;
                    self.assertions = true;
                    // Inline n changes the dot atom. Anchor checks use the
                    // command's outer flags, which never enable multiline.
                    Hir::look(if byte == b'^' { Look::Start } else { Look::End })
                }
                _ => {
                    self.at += 1;
                    literal(u32::from(byte), self.flags.nocase)
                }
            };
            let atom = self.postfix(atom)?;
            frames.last_mut().unwrap().push(atom);
        }
        if frames.len() != 1 {
            return Err(invalid("Missing ')'"));
        }
        if let Some(reference) = self.backref {
            if self.approximate {
                return Err(invalid("Invalid regexp"));
            }
            if reference > self.groups {
                return Err(invalid("Invalid back reference"));
            }
            return Err(error(
                "ERR regular expression backreferences are not supported",
            ));
        }
        let (mut hir, source) = frames.pop().unwrap().finish()?;
        if self.literal_allowed && source.is_literal_expression(self.initial_nocase) {
            hir = fold_literal_expression(hir, self.initial_nocase);
            self.assertions = false;
        }
        Ok(Parsed {
            hir,
            assertions: self.assertions,
        })
    }

    // Whether this extension opens a scoped, noncapturing group.
    fn extension(&mut self) -> io::Result<bool> {
        let mut enable = true;
        loop {
            match self.take() {
                Some(b'i') => {
                    self.literal_allowed &= self.flags.nocase == enable;
                    self.flags.nocase = enable;
                }
                Some(b'n') => {
                    self.literal_allowed &= self.flags.newline == enable;
                    self.flags.newline = enable;
                }
                Some(b'r') => {
                    self.literal_allowed &= self.flags.right == enable;
                    self.flags.right = enable;
                }
                Some(b'U') => {
                    self.literal_allowed &= self.flags.ungreedy == enable;
                    self.flags.ungreedy = enable;
                }
                Some(b'-') => enable = false,
                Some(b':') => return Ok(true),
                Some(b')') => return Ok(false),
                Some(b'#') => {
                    while let Some(byte) = self.take() {
                        if byte == b')' {
                            return Ok(false);
                        }
                    }
                    return Err(invalid("Invalid regexp"));
                }
                _ => return Err(invalid("Invalid regexp")),
            }
        }
    }

    fn escape(&mut self) -> io::Result<Hir> {
        let byte = self.take().ok_or_else(|| invalid("Trailing backslash"))?;
        let value = match byte {
            b't' => b'\t',
            b'n' => b'\n',
            b'r' => b'\r',
            b'f' => 12,
            b'a' => 7,
            b'e' => 27,
            b'w' | b'W' | b's' | b'S' | b'd' | b'D' => {
                self.literal_allowed = false;
                let mut set = [false; 256];
                for (i, yes) in set.iter_mut().enumerate() {
                    let b = i as u8;
                    *yes = match byte.to_ascii_lowercase() {
                        b'w' => b.is_ascii_alphanumeric() || b == b'_',
                        b's' => b.is_ascii_whitespace() || b == 11,
                        _ => b.is_ascii_digit(),
                    } ^ byte.is_ascii_uppercase();
                }
                return Ok(class(&set));
            }
            b'b' | b'B' | b'<' | b'>' => {
                self.assertions = true;
                return Ok(Hir::look(match byte {
                    b'b' => Look::WordAscii,
                    b'B' => Look::WordAsciiNegate,
                    b'<' => Look::WordStartAscii,
                    _ => Look::WordEndAscii,
                }));
            }
            b'x' => {
                let mut value = 0u32;
                let bracketed = self.peek() == Some(b'{');
                if bracketed {
                    self.at += 1;
                }
                let limit = if bracketed { 8 } else { 2 };
                for _ in 0..limit {
                    let Some(digit) = self.peek().and_then(|b| char::from(b).to_digit(16)) else {
                        break;
                    };
                    value = value * 16 + digit;
                    self.at += 1;
                }
                if bracketed && self.take() != Some(b'}') {
                    return Err(invalid("Missing '}'"));
                }
                return Ok(literal(value, false));
            }
            b'0'..=b'9' => {
                self.backref = Some(self.backref.unwrap_or(0).max(u32::from(byte - b'0')));
                return Ok(Hir::empty());
            }
            other => other,
        };
        // An escaped literal is a byte even when unescaped literals use NOCASE.
        Ok(literal(u32::from(value), false))
    }

    fn bracket(&mut self) -> io::Result<Hir> {
        let negate = self.peek() == Some(b'^');
        if negate {
            self.at += 1;
        }
        let first = self.at;
        let mut set = [false; 256];
        loop {
            let byte = self.peek().ok_or_else(|| invalid("Missing ']'"))?;
            if byte == b']' && self.at != first {
                self.at += 1;
                break;
            }
            if self.bytes.get(self.at + 1) == Some(&b'-')
                && self.bytes.get(self.at + 2).is_some_and(|&b| b != b']')
            {
                let end = self.bytes[self.at + 2];
                self.at += 3;
                if byte > end {
                    return Err(invalid("Invalid character range"));
                }
                self.literal_allowed &= byte == end;
                set[usize::from(byte)..=usize::from(end)].fill(true);
            } else if byte == b'[' && matches!(self.bytes.get(self.at + 1), Some(b'.' | b'=')) {
                return Err(invalid("Unknown collating element"));
            } else if byte == b'[' && self.bytes.get(self.at + 1) == Some(&b':') {
                self.at += 2;
                let start = self.at;
                while self.peek().is_some_and(|b| b != b':') {
                    self.at += 1;
                }
                if self.peek().is_none() {
                    return Err(invalid("Unknown character class name"));
                }
                add_class(&mut set, &self.bytes[start..self.at])?;
                self.literal_allowed = false;
                self.at += 2;
                if self.at > self.bytes.len() {
                    return Err(invalid("Missing ']'"));
                }
            } else {
                if byte == b'-'
                    && self.at != first
                    && self.bytes.get(self.at + 1).is_some_and(|&b| b != b']')
                {
                    return Err(invalid("Invalid character range"));
                }
                set[usize::from(byte)] = true;
                self.at += 1;
            }
        }
        if self.flags.nocase {
            for byte in b'a'..=b'z' {
                let upper = byte.to_ascii_uppercase();
                if set[usize::from(byte)] || set[usize::from(upper)] {
                    set[usize::from(byte)] = true;
                    set[usize::from(upper)] = true;
                }
            }
        }
        if negate {
            self.literal_allowed = false;
            for bit in &mut set {
                *bit = !*bit;
            }
        }
        Ok(class(&set))
    }

    fn postfix(&mut self, mut atom: Hir) -> io::Result<Hir> {
        loop {
            let (min, max) = match self.peek() {
                Some(b'*') => {
                    self.at += 1;
                    (0, None)
                }
                Some(b'+') => {
                    self.at += 1;
                    (1, None)
                }
                Some(b'?') => {
                    self.at += 1;
                    (0, Some(1))
                }
                Some(b'{') => {
                    self.at += 1;
                    self.bound()?
                }
                _ => break,
            };
            match self.peek() {
                Some(b'?') => {
                    self.at += 1;
                }
                Some(b'*' | b'+') => return Err(invalid("Invalid use of repetition operators")),
                _ => {}
            }
            self.literal_allowed = false;
            // Quantifying a zero-width assertion retains that assertion on the
            // empty path. An explicit zero count still removes the atom.
            if atom.properties().maximum_len() != Some(0) || max == Some(0) {
                atom = Hir::repetition(Repetition {
                    min,
                    max,
                    greedy: true,
                    sub: Box::new(atom),
                });
            }
        }
        Ok(atom)
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        let mut value = 0u32;
        while let Some(b'0'..=b'9') = self.peek() {
            value = value
                .saturating_mul(10)
                .saturating_add(u32::from(self.take().unwrap() - b'0'));
        }
        (self.at != start).then_some(value)
    }

    fn bound(&mut self) -> io::Result<(u32, Option<u32>)> {
        let start = self.at;
        let mut min = self.number();
        let mut max = min;
        if self.peek() == Some(b',') {
            self.at += 1;
            min = Some(min.unwrap_or(0));
            max = self.number();
        }
        if min.zip(max).is_some_and(|(a, b)| a > b) {
            return Err(invalid("Invalid contents of {}"));
        }
        if min.is_some_and(|v| v > 255) || max.is_some_and(|v| v > 255) {
            return Err(invalid("Maximum repetition in {} larger than 255"));
        }
        // Approximate costs are accepted by the language, but ARGREP's matcher
        // performs exact matching. Validate the grammar without adding costs.
        let (mut counts, mut costs) = (false, false);
        loop {
            let before = self.at;
            if !counts {
                while self.at + 1 < self.bytes.len() {
                    match self.peek().unwrap() {
                        b'+' | b'-' | b'#' | b'~' => {
                            let token = self.take().unwrap();
                            self.number();
                            self.approximate = true;
                            if token != b'~' {
                                counts = true;
                            }
                        }
                        b',' | b' ' => {
                            self.at += 1;
                        }
                        _ => break,
                    }
                }
            }
            if !costs {
                while self.at + 1 < self.bytes.len() {
                    match self.peek().unwrap() {
                        b'+' | b' ' => {
                            self.at += 1;
                        }
                        b',' => {
                            self.at += 1;
                            break;
                        }
                        b'<' => {
                            self.at += 1;
                            while self.peek() == Some(b' ') {
                                self.at += 1;
                            }
                            self.number();
                            self.approximate = true;
                        }
                        b'0'..=b'9' => {
                            self.number();
                            if !matches!(self.take(), Some(b'i' | b'd' | b's')) {
                                return Err(invalid("Invalid contents of {}"));
                            }
                            self.approximate = true;
                            costs = true;
                        }
                        _ => break,
                    }
                }
            }
            if self.at == before {
                break;
            }
        }
        if self.peek().is_none() {
            return Err(invalid("Missing '}'"));
        }
        if self.at == start || self.take() != Some(b'}') {
            return Err(invalid("Invalid contents of {}"));
        }
        Ok(if min.is_none() && max.is_none() {
            (1, Some(1))
        } else {
            (min.unwrap_or(0), max)
        })
    }
}

fn literal(value: u32, nocase: bool) -> Hir {
    let Ok(byte) = u8::try_from(value) else {
        return Hir::fail();
    };
    if nocase && byte.is_ascii_alphabetic() {
        let mut set = [false; 256];
        set[usize::from(byte.to_ascii_lowercase())] = true;
        set[usize::from(byte.to_ascii_uppercase())] = true;
        class(&set)
    } else {
        Hir::literal([byte])
    }
}

fn class(set: &[bool; 256]) -> Hir {
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < set.len() {
        if !set[at] {
            at += 1;
            continue;
        }
        let start = at;
        while at + 1 < set.len() && set[at + 1] {
            at += 1;
        }
        ranges.push(ClassBytesRange::new(start as u8, at as u8));
        at += 1;
    }
    Hir::class(Class::Bytes(ClassBytes::new(ranges)))
}

// Only the first structurally nullable alternative supplies an empty path.
// Later alternatives still contribute every path that consumes a byte.
fn empty_path(hir: &Hir) -> Hir {
    match hir.kind() {
        HirKind::Look(look) => Hir::look(*look),
        HirKind::Concat(parts) => Hir::concat(parts.iter().map(empty_path).collect()),
        HirKind::Alternation(parts) => parts
            .iter()
            .find(|p| p.properties().minimum_len() == Some(0))
            .map_or_else(Hir::empty, empty_path),
        HirKind::Repetition(rep) if rep.sub.properties().minimum_len() == Some(0) => {
            empty_path(&rep.sub)
        }
        _ => Hir::empty(),
    }
}

fn nonempty(hir: &Hir, budget: &mut usize) -> io::Result<Hir> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| invalid("Out of memory"))?;
    if hir.properties().minimum_len().is_none_or(|n| n > 0) {
        return Ok(hir.clone());
    }
    if hir.properties().maximum_len() == Some(0) {
        return Ok(Hir::fail());
    }
    Ok(match hir.kind() {
        HirKind::Alternation(parts) => Hir::alternation(
            parts
                .iter()
                .map(|p| nonempty(p, budget))
                .collect::<io::Result<Vec<_>>>()?,
        ),
        HirKind::Concat(parts) => {
            let mut alternatives = Vec::new();
            let mut prefix = Vec::new();
            for (i, part) in parts.iter().enumerate() {
                let mut branch = prefix.clone();
                branch.push(nonempty(part, budget)?);
                *budget = budget
                    .checked_sub(parts.len() - i - 1)
                    .ok_or_else(|| invalid("Out of memory"))?;
                branch.extend_from_slice(&parts[i + 1..]);
                alternatives.push(Hir::concat(branch));
                if part.properties().minimum_len() != Some(0) {
                    break;
                }
                prefix.push(empty_path(part));
            }
            Hir::alternation(alternatives)
        }
        HirKind::Repetition(rep) => {
            if rep.sub.properties().minimum_len() != Some(0) {
                Hir::repetition(Repetition {
                    min: rep.min.max(1),
                    max: rep.max,
                    greedy: rep.greedy,
                    sub: rep.sub.clone(),
                })
            } else {
                let first = nonempty(&rep.sub, budget)?;
                let mut alternatives = Vec::new();
                for skipped in 0..rep.min.max(1) {
                    let mut parts = Vec::new();
                    if skipped > 0 {
                        parts.push(empty_path(&rep.sub));
                    }
                    parts.push(first.clone());
                    parts.push(Hir::repetition(Repetition {
                        min: rep.min.saturating_sub(skipped + 1),
                        max: rep.max.map(|v| v - skipped - 1),
                        greedy: rep.greedy,
                        sub: rep.sub.clone(),
                    }));
                    alternatives.push(Hir::concat(parts));
                }
                Hir::alternation(alternatives)
            }
        }
        _ => hir.clone(),
    })
}

// Preserve only syntax distinctions that influence literal-expression
// semantics, before the HIR engine factors alternatives into character classes.
enum Shape {
    Literal,
    Class { simple: bool },
    Anchor(Look),
    Concat(Vec<Shape>),
    Alt(Vec<Shape>),
    Other,
}
impl Shape {
    fn atom(hir: &Hir) -> Self {
        match hir.kind() {
            HirKind::Literal(value) if !value.0.is_empty() => Self::Literal,
            HirKind::Class(Class::Bytes(set)) => {
                let mut bytes = set.iter().flat_map(|r| r.start()..=r.end());
                match (bytes.next(), bytes.next(), bytes.next()) {
                    (None, _, _) => Self::Other,
                    (Some(_), None, _) => Self::Literal,
                    (Some(a), Some(b), None) => Self::Class {
                        simple: a.eq_ignore_ascii_case(&b),
                    },
                    _ => Self::Class { simple: false },
                }
            }
            HirKind::Look(look) => Self::Anchor(*look),
            _ => Self::Other,
        }
    }
    fn concat(mut parts: Vec<Self>) -> Self {
        if parts.len() == 1 {
            return parts.pop().unwrap();
        }
        let mut flat = Vec::new();
        for part in parts {
            match part {
                Self::Concat(parts) => flat.extend(parts),
                p => flat.push(p),
            }
        }
        if flat.is_empty() {
            Self::Other
        } else {
            Self::Concat(flat)
        }
    }
    fn simple(&self, nocase: bool) -> bool {
        match self {
            Self::Literal => true,
            Self::Class { simple } => nocase && *simple,
            Self::Concat(parts) => parts.iter().all(|p| p.simple(nocase)),
            _ => false,
        }
    }
    fn alternatives(&self, nocase: bool) -> bool {
        match self {
            Self::Alt(parts) => parts.iter().all(|p| p.alternatives(nocase)),
            Self::Class { .. } => true,
            _ => self.simple(nocase),
        }
    }
    fn is_literal_expression(&self, nocase: bool) -> bool {
        let parts = match self {
            Self::Concat(parts) => parts.as_slice(),
            _ => std::slice::from_ref(self),
        };
        let start = usize::from(matches!(parts.first(), Some(Self::Anchor(Look::Start))));
        let end = parts.len() - usize::from(matches!(parts.last(), Some(Self::Anchor(Look::End))));
        if start >= end {
            return false;
        }
        if end - start == 1 {
            return parts[start].alternatives(nocase);
        }
        parts[start..end].iter().all(|p| p.simple(nocase))
    }
}

fn fold_literal_expression(hir: Hir, nocase: bool) -> Hir {
    if !nocase {
        return hir;
    }
    match hir.into_kind() {
        HirKind::Empty => Hir::empty(),
        HirKind::Literal(value) => Hir::concat(
            value
                .0
                .iter()
                .map(|&b| literal(u32::from(b), true))
                .collect(),
        ),
        HirKind::Class(Class::Bytes(mut set)) => {
            set.case_fold_simple();
            Hir::class(Class::Bytes(set))
        }
        HirKind::Class(Class::Unicode(set)) => {
            // HIR may combine byte literals into a Unicode class when factoring
            // alternatives. Preserve it while folding ASCII only.
            let mut ranges = set.ranges().to_vec();
            for byte in b'a'..=b'z' {
                let lower = char::from(byte);
                let upper = char::from(byte.to_ascii_uppercase());
                if set.iter().any(|r| {
                    (r.start()..=r.end()).contains(&lower) || (r.start()..=r.end()).contains(&upper)
                }) {
                    ranges.push(regex_syntax::hir::ClassUnicodeRange::new(lower, lower));
                    ranges.push(regex_syntax::hir::ClassUnicodeRange::new(upper, upper));
                }
            }
            Hir::class(Class::Unicode(regex_syntax::hir::ClassUnicode::new(ranges)))
        }
        HirKind::Concat(parts) => Hir::concat(
            parts
                .into_iter()
                .map(|p| fold_literal_expression(p, true))
                .collect(),
        ),
        HirKind::Alternation(parts) => Hir::alternation(
            parts
                .into_iter()
                .map(|p| fold_literal_expression(p, true))
                .collect(),
        ),
        HirKind::Look(look) => Hir::look(look),
        HirKind::Repetition(mut repeat) => {
            repeat.sub = Box::new(fold_literal_expression(*repeat.sub, true));
            Hir::repetition(repeat)
        }
        HirKind::Capture(mut capture) => {
            capture.sub = Box::new(fold_literal_expression(*capture.sub, true));
            Hir::capture(capture)
        }
    }
}

fn add_class(set: &mut [bool; 256], name: &[u8]) -> io::Result<()> {
    fn populate(set: &mut [bool; 256], accepts: impl Fn(u8) -> bool) {
        for (i, yes) in set.iter_mut().enumerate() {
            *yes |= accepts(i as u8);
        }
    }
    match name {
        b"alnum" => populate(set, |b| b.is_ascii_alphanumeric()),
        b"alpha" => populate(set, |b| b.is_ascii_alphabetic()),
        b"cntrl" => populate(set, |b| b.is_ascii_control()),
        b"digit" => populate(set, |b| b.is_ascii_digit()),
        b"graph" => populate(set, |b| b.is_ascii_graphic()),
        b"lower" => populate(set, |b| b.is_ascii_lowercase()),
        b"print" => populate(set, |b| b.is_ascii_graphic() || b == b' '),
        b"punct" => populate(set, |b| b.is_ascii_punctuation()),
        b"space" => populate(set, |b| b.is_ascii_whitespace() || b == 11),
        b"upper" => populate(set, |b| b.is_ascii_uppercase()),
        b"xdigit" => populate(set, |b| b.is_ascii_hexdigit()),
        _ => return Err(invalid("Unknown character class name")),
    }
    Ok(())
}
