//! Tagalog affix and reduplication rules. All edits preserve UTF-8 boundaries.
use std::borrow::Cow;

fn vowel(byte: u8) -> bool {
    b"aeiou".contains(&byte)
}
fn remainder(value: &str, minimum: usize, vowels: usize) -> bool {
    value.len() >= minimum
        && value
            .bytes()
            .filter(|byte| vowel(*byte))
            .take(vowels)
            .count()
            == vowels
}
fn prefix(word: &mut Cow<'_, str>) -> bool {
    const PREFIXES: &[&str] = &[
        "nakikipag",
        "pakikipag",
        "pinakama",
        "panganga",
        "makapag",
        "nakapag",
        "tagapag",
        "makipag",
        "nakipag",
        "pagpapa",
        "pinagka",
        "pakiki",
        "napaka",
        "pinaka",
        "ipinag",
        "magpa",
        "pagka",
        "pinag",
        "mapag",
        "mapa",
        "taga",
        "ipag",
        "tiga",
        "pala",
        "pina",
        "pang",
        "naka",
        "nang",
        "mang",
        "sing",
        "ipa",
        "pam",
        "pan",
        "pag",
        "tag",
        "mai",
        "mag",
        "nam",
        "nag",
        "man",
        "may",
        "ma",
        "na",
        "ni",
        "pa",
        "ka",
    ];
    for prefix in PREFIXES {
        let Some(rest) = word.strip_prefix(prefix) else {
            continue;
        };
        if *prefix == "ka" && rest.starts_with("ny") {
            continue;
        }
        if *prefix == "panganga" {
            if remainder(rest, 1, 1) {
                word.to_mut().replace_range(..prefix.len(), "ka");
                return true;
            }
        } else if remainder(rest, 3, 2) {
            word.to_mut().replace_range(..prefix.len(), "");
            return true;
        }
    }
    false
}
fn duplicate(word: &mut Cow<'_, str>) -> bool {
    if word.len() >= 5 && vowel(word.as_bytes()[0]) && word.as_bytes()[0] == word.as_bytes()[1] {
        word.to_mut().remove(0);
        return true;
    }
    for (characters, minimum) in [(2, 6), (3, 9)] {
        if word.len() < minimum {
            continue;
        }
        let end = word
            .chars()
            .take(characters)
            .map(char::len_utf8)
            .sum::<usize>();
        if word
            .get(end..)
            .is_some_and(|rest| rest.starts_with(&word[..end]))
        {
            word.to_mut().replace_range(..end, "");
            return true;
        }
    }
    false
}
fn infix(word: &mut Cow<'_, str>) -> bool {
    if word.len() < 5 || vowel(word.as_bytes()[0]) {
        return false;
    }
    let start = word.chars().next().unwrap().len_utf8();
    let rest = &word[start..];
    if let Some(rest) = rest.strip_prefix("um").or_else(|| rest.strip_prefix("in"))
        && rest.as_bytes().first().is_some_and(|byte| vowel(*byte))
        && remainder(rest, 2, 2)
    {
        word.to_mut().replace_range(start..start + 2, "");
        return true;
    }
    false
}
fn suffix(word: &mut Cow<'_, str>, changed: bool, foreign: bool) -> bool {
    if word.ends_with(['g'])
        && ["yong", "iong", "tong"]
            .iter()
            .any(|end| word.ends_with(end))
        && remainder(&word[..word.len() - 1], 3, 2)
    {
        word.to_mut().pop();
        return true;
    }
    if word.len() >= 7 && word.ends_with("ng") {
        let rest = &word[..word.len() - 2];
        if rest.as_bytes().last().is_some_and(|byte| vowel(*byte)) && remainder(rest, 3, 2) {
            let end = rest.len();
            word.to_mut().truncate(end);
            return true;
        }
    }
    for suffix in ["han", "hin", "in", "an"] {
        let Some(rest) = word.strip_suffix(suffix) else {
            continue;
        };
        if !remainder(rest, 3, 2) {
            return false;
        }
        let allowed = match suffix {
            "han" | "hin" => true,
            "in" => changed,
            "an" => {
                !foreign && (changed || rest.len() >= 5 && !vowel(rest.as_bytes()[rest.len() - 1]))
            }
            _ => unreachable!(),
        };
        if allowed {
            let end = rest.len();
            word.to_mut().truncate(end);
            return true;
        }
        return false;
    }
    false
}
pub(super) fn stem(input: &str) -> Cow<'_, str> {
    match input {
        "araw-araw" => return Cow::Borrowed("araw"),
        "kanyang" => return Cow::Borrowed("kanya"),
        "alipin" | "alitan" | "asian" | "baitang" | "bakasyon" | "baybayin" | "birheng"
        | "buhangin" | "bulwagan" | "dinamita" | "dinastiya" | "kalakal" | "kamara"
        | "kampanya" | "kapangyarihan" | "kapilya" | "kapital" | "karapatan" | "karera"
        | "kailangan" => return Cow::Borrowed(input),
        _ => {}
    }
    let foreign = input.bytes().any(|byte| b"cfjqvxz".contains(&byte));
    let mut word = Cow::Borrowed(input);
    let mut changed = prefix(&mut word);
    changed |= prefix(&mut word);
    changed |= duplicate(&mut word);
    changed |= infix(&mut word);
    changed |= duplicate(&mut word);
    changed |= suffix(&mut word, changed, foreign);
    if changed {
        let size = word.len();
        if size >= 4 {
            match word.as_bytes()[size - 1] {
                b'u' => word.to_mut().replace_range(size - 1.., "o"),
                b'r' => word.to_mut().replace_range(size - 1.., "d"),
                b'h' if vowel(word.as_bytes()[size - 2]) => {
                    word.to_mut().pop();
                }
                _ => {}
            }
        }
        if word.len() >= 4 {
            let size = word.chars().next().unwrap().len_utf8();
            if word[size..].starts_with(&word[..size]) {
                word.to_mut().replace_range(..size, "");
            }
        }
    }
    word
}
