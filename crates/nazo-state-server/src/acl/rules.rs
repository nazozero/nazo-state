use super::{Denied, digest};
use crate::{commands, resp::Args};
use nazo_state::ByteGlob;
use std::collections::BTreeSet;

// ACL output and PSUBSCRIBE compare the original bytes, even for equivalent globs.
#[derive(Clone, PartialEq)]
pub(super) struct Pattern {
    raw: Box<[u8]>,
    glob: Option<ByteGlob>,
}

impl Pattern {
    fn new(raw: &[u8]) -> Self {
        // Successful literal and prefix matches cost at most one step per
        // pattern byte. Longer rules still need the interpreter's work limit.
        let literal = raw.strip_suffix(b"*").unwrap_or(raw);
        let compile =
            raw.len() > commands::scan::MATCH_WORK || commands::scan::has_glob_meta(literal);
        Self {
            raw: raw.into(),
            glob: compile.then(|| ByteGlob::new(raw)),
        }
    }

    fn matches(&self, value: &[u8]) -> bool {
        if let Some(glob) = &self.glob {
            return commands::scan::member_matches(glob, value);
        }
        match self.raw.strip_suffix(b"*") {
            Some(prefix) => value.starts_with(prefix),
            None => value == self.raw.as_ref(),
        }
    }

    #[cfg(feature = "search")]
    pub(super) fn covers_prefix(&self, prefix: &[u8]) -> bool {
        let Some(before_star) = self.raw.strip_suffix(b"*") else {
            return false;
        };
        let escapes = before_star
            .iter()
            .rev()
            .take_while(|&&byte| byte == b'\\')
            .count();
        escapes.is_multiple_of(2) && self.matches(prefix)
    }
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Selector {
    pub commands: Vec<(bool, Vec<u8>)>,
    pub keys: Vec<(u8, Pattern)>,
    pub channels: Vec<Pattern>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Settings {
    pub enabled: bool,
    pub nopass: bool,
    pub sanitize: bool,
    pub passwords: BTreeSet<[u8; 32]>,
    pub root: Selector,
    pub selectors: Vec<Selector>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            nopass: false,
            sanitize: true,
            passwords: BTreeSet::new(),
            root: Selector::default(),
            selectors: Vec::new(),
        }
    }
}
impl Settings {
    pub fn default_user() -> Self {
        Self {
            enabled: true,
            nopass: true,
            root: Selector {
                commands: vec![(true, b"@all".to_vec())],
                keys: vec![(3, Pattern::new(b"*"))],
                channels: vec![Pattern::new(b"*")],
            },
            ..Default::default()
        }
    }
    pub fn unrestricted(&self) -> bool {
        matches!(self.root.commands.as_slice(), [(true, name)] if name == b"@all")
            && self
                .root
                .keys
                .iter()
                .any(|(access, pattern)| *access == 3 && pattern.raw.as_ref() == b"*")
            && self
                .root
                .channels
                .iter()
                .any(|pattern| pattern.raw.as_ref() == b"*")
    }
    pub fn apply(&mut self, words: &[&[u8]]) -> Result<(), (Vec<u8>, &'static str)> {
        let mut i = 0;
        while let Some(word) = words.get(i).copied() {
            if word.starts_with(b"(") {
                let mut group = word[1..].to_vec();
                while !group.ends_with(b")") {
                    i += 1;
                    let next = words.get(i).ok_or_else(|| {
                        (
                            word.to_vec(),
                            "Unmatched parenthesis in acl selector starting at",
                        )
                    })?;
                    group.push(b' ');
                    group.extend_from_slice(next);
                }
                group.pop();
                let mut selector = Selector::default();
                for token in group
                    .split(|b| b.is_ascii_whitespace())
                    .filter(|s| !s.is_empty())
                {
                    selector
                        .apply(token)
                        .map_err(|error| (token.to_vec(), error))?;
                }
                self.selectors.push(selector);
            } else {
                self.modifier(word)
                    .map_err(|error| (word.to_vec(), error))?;
            }
            i += 1;
        }
        Ok(())
    }
    fn modifier(&mut self, word: &[u8]) -> Result<(), &'static str> {
        match word {
            b"on" => self.enabled = true,
            b"off" => self.enabled = false,
            b"nopass" => {
                self.nopass = true;
                self.passwords.clear();
            }
            b"resetpass" => {
                self.nopass = false;
                self.passwords.clear();
            }
            b"reset" => *self = Self::default(),
            b"sanitize-payload" => self.sanitize = true,
            b"skip-sanitize-payload" => self.sanitize = false,
            b"clearselectors" => self.selectors.clear(),
            _ if word.starts_with(b">") => {
                self.nopass = false;
                self.passwords.insert(digest(&word[1..]));
            }
            _ if word.starts_with(b"<") => {
                self.passwords.remove(&digest(&word[1..]));
            }
            _ if matches!(word.first(), Some(b'#' | b'!')) => {
                let hash = super::unhex(&word[1..]).ok_or("The password hash must be exactly 64 characters and contain only lowercase hexadecimal characters")?;
                if word[0] == b'#' {
                    self.nopass = false;
                    self.passwords.insert(hash);
                } else {
                    self.passwords.remove(&hash);
                }
            }
            _ => self.root.apply(word)?,
        }
        Ok(())
    }
    pub fn unrestricted_keys(&self, args: Args<'_>, access: u8) -> bool {
        std::iter::once(&self.root)
            .chain(&self.selectors)
            .any(|selector| {
                selector.keys.iter().any(|(granted, pattern)| {
                    granted & access == access && pattern.raw.as_ref() == b"*"
                }) && selector.check(args).is_ok()
            })
    }
    #[cfg(feature = "timeseries")]
    pub fn key_allowed(&self, _args: Args<'_>, key: &[u8], access: u8) -> bool {
        std::iter::once(&self.root)
            .chain(&self.selectors)
            .any(|selector| {
                selector
                    .keys
                    .iter()
                    .any(|(granted, pattern)| granted & access == access && pattern.matches(key))
            })
    }
    pub fn check(&self, args: Args<'_>) -> Result<(), Denied> {
        let mut first = self.root.check(args);
        if first.is_ok() {
            return first;
        }
        for selector in &self.selectors {
            let result = selector.check(args);
            if result.is_ok() {
                return result;
            }
            if matches!(first, Err(Denied::Command(_))) {
                first = result;
            }
        }
        first
    }
}

impl Selector {
    fn apply(&mut self, word: &[u8]) -> Result<(), &'static str> {
        match word {
            b"allcommands" | b"+@all" => {
                self.commands.clear();
                self.commands.push((true, b"@all".to_vec()));
            }
            b"nocommands" | b"-@all" => {
                self.commands.clear();
            }
            b"allkeys" | b"~*" => {
                self.keys.clear();
                self.keys.push((3, Pattern::new(b"*")));
            }
            b"resetkeys" => self.keys.clear(),
            b"allchannels" | b"&*" => {
                self.channels.clear();
                self.channels.push(Pattern::new(b"*"));
            }
            b"resetchannels" => self.channels.clear(),
            _ if matches!(word.first(), Some(b'+' | b'-')) => {
                let name = word[1..].to_ascii_lowercase();
                if let Some(category) = name.strip_prefix(b"@") {
                    if !commands::metadata::names().iter().any(|row| {
                        row.details()
                            .categories()
                            .iter()
                            .any(|tag| tag.as_bytes().get(1..) == Some(category))
                    }) {
                        return Err("Unknown command or category name in ACL");
                    }
                } else if commands::metadata::named(&name).is_none() {
                    return Err("Unknown command or category name in ACL");
                }
                self.commands.retain(|(_, old)| old != &name);
                self.commands.push((word[0] == b'+', name));
            }
            _ if word.starts_with(b"~") || word.starts_with(b"%") => {
                let (access, pattern) = if let Some(pattern) = word.strip_prefix(b"~") {
                    (3, pattern)
                } else if let Some(pattern) = word.strip_prefix(b"%R~") {
                    (1, pattern)
                } else if let Some(pattern) = word.strip_prefix(b"%W~") {
                    (2, pattern)
                } else if let Some(pattern) = word.strip_prefix(b"%RW~") {
                    (3, pattern)
                } else {
                    return Err("Syntax error");
                };
                if self
                    .keys
                    .iter()
                    .any(|(a, p)| *a == 3 && p.raw.as_ref() == b"*")
                {
                    return Err(
                        "Adding a pattern after the * pattern (or the 'allkeys' flag) is not valid and does not have any effect. Try 'resetkeys' to start with an empty list of patterns",
                    );
                }
                if let Some((old, _)) = self
                    .keys
                    .iter_mut()
                    .find(|(_, old)| old.raw.as_ref() == pattern)
                {
                    *old |= access;
                } else {
                    self.keys.push((access, Pattern::new(pattern)));
                }
            }
            _ if word.starts_with(b"&") => {
                if self.channels.iter().any(|p| p.raw.as_ref() == b"*") {
                    return Err(
                        "Adding a pattern after the * pattern (or the 'allchannels' flag) is not valid and does not have any effect. Try 'resetchannels' to start with an empty list of channels",
                    );
                }
                if !self.channels.iter().any(|p| p.raw.as_ref() == &word[1..]) {
                    self.channels.push(Pattern::new(&word[1..]));
                }
            }
            _ => return Err("Syntax error"),
        }
        Ok(())
    }
    fn check(&self, args: Args<'_>) -> Result<(), Denied> {
        let Some((name, row)) = commands::acl_metadata(args) else {
            return Ok(());
        };
        let mut allowed = false;
        for (grant, rule) in &self.commands {
            let matched = if rule == b"@all" {
                true
            } else if rule.starts_with(b"@") {
                row.details()
                    .categories()
                    .iter()
                    .any(|tag| tag.as_bytes() == rule)
            } else {
                name.as_bytes() == rule
                    || name
                        .as_bytes()
                        .strip_prefix(rule.as_slice())
                        .is_some_and(|suffix| suffix.starts_with(b"|"))
            };
            if matched {
                allowed = *grant;
            }
        }
        if !allowed {
            return Err(Denied::Command(row.display.as_bytes().to_vec()));
        }
        let mut denied = None;
        let valid =
            commands::visit_keys(args, 0, row, |key, flags| {
                if denied.is_none() {
                    let flags = flags.as_array().unwrap();
                    let read = flags.iter().any(|flag| flag == "access")
                        && !(args.at(0).eq_ignore_ascii_case(b"SET")
                            && !args
                                .tail(3)
                                .any(|option| option.eq_ignore_ascii_case(b"GET")));
                    let write = flags
                        .iter()
                        .any(|flag| flag == "update" || flag == "insert" || flag == "delete");
                    let required = u8::from(read) | (u8::from(write) << 1);
                    if !self.keys.iter().any(|(access, pattern)| {
                        access & required == required && pattern.matches(key)
                    }) {
                        denied = Some(key);
                    }
                }
                Ok(())
            });
        // Invalid key specifications are rejected by command validation.
        if valid.is_ok()
            && let Some(key) = denied
        {
            return Err(Denied::Key(key.to_vec()));
        }
        let verb = args.at(0);
        let channels =
            if verb.eq_ignore_ascii_case(b"PUBLISH") || verb.eq_ignore_ascii_case(b"SPUBLISH") {
                args.tail(1).take(1)
            } else if [b"SUBSCRIBE".as_slice(), b"SSUBSCRIBE", b"PSUBSCRIBE"]
                .iter()
                .any(|v| verb.eq_ignore_ascii_case(v))
            {
                args.tail(1).take(usize::MAX)
            } else {
                args.tail(1).take(0)
            };
        for channel in channels {
            let pattern_subscription = verb.eq_ignore_ascii_case(b"PSUBSCRIBE");
            if !self.channels.iter().any(|pattern| {
                if pattern_subscription {
                    pattern.raw.as_ref() == b"*" || pattern.raw.as_ref() == channel
                } else {
                    pattern.matches(channel)
                }
            }) {
                return Err(Denied::Channel(channel.to_vec()));
            }
        }
        Ok(())
    }
    pub fn command_text(&self) -> Vec<u8> {
        let base_all = self
            .commands
            .first()
            .is_some_and(|(grant, name)| *grant && name == b"@all");
        let mut text = if base_all {
            b"+@all".to_vec()
        } else {
            b"-@all".to_vec()
        };
        for (grant, name) in self.commands.iter().skip(usize::from(base_all)) {
            text.push(b' ');
            text.push(if *grant { b'+' } else { b'-' });
            text.extend_from_slice(name);
        }
        text
    }
    pub fn keys_text(&self) -> Vec<u8> {
        self.keys
            .iter()
            .map(|(access, pattern)| {
                let mut text = match access {
                    1 => b"%R~".to_vec(),
                    2 => b"%W~".to_vec(),
                    _ => b"~".to_vec(),
                };
                text.extend_from_slice(&pattern.raw);
                text
            })
            .collect::<Vec<_>>()
            .join(&b' ')
    }
    pub fn channels_text(&self) -> Vec<u8> {
        self.channels
            .iter()
            .map(|pattern| {
                let mut value = vec![b'&'];
                value.extend_from_slice(&pattern.raw);
                value
            })
            .collect::<Vec<_>>()
            .join(&b' ')
    }
}
