use super::{snowball, tagalog};
use std::borrow::Cow;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Arabic,
    Armenian,
    Basque,
    Catalan,
    Chinese,
    Danish,
    Dutch,
    English,
    Finnish,
    French,
    German,
    Greek,
    Hindi,
    Hungarian,
    Indonesian,
    Irish,
    Italian,
    Lithuanian,
    Malay,
    Nepali,
    Norwegian,
    Portuguese,
    Romanian,
    Russian,
    Serbian,
    Spanish,
    Swedish,
    Tagalog,
    Tamil,
    Turkish,
    Yiddish,
}
impl Language {
    pub fn parse(name: &[u8]) -> Option<Self> {
        if name.eq_ignore_ascii_case(b"arabic") {
            return Some(Self::Arabic);
        }
        if name.eq_ignore_ascii_case(b"armenian") {
            return Some(Self::Armenian);
        }
        if name.eq_ignore_ascii_case(b"basque") {
            return Some(Self::Basque);
        }
        if name.eq_ignore_ascii_case(b"catalan") {
            return Some(Self::Catalan);
        }
        if name.eq_ignore_ascii_case(b"chinese") {
            return Some(Self::Chinese);
        }
        if name.eq_ignore_ascii_case(b"danish") {
            return Some(Self::Danish);
        }
        if name.eq_ignore_ascii_case(b"dutch") {
            return Some(Self::Dutch);
        }
        if name.eq_ignore_ascii_case(b"english") {
            return Some(Self::English);
        }
        if name.eq_ignore_ascii_case(b"finnish") {
            return Some(Self::Finnish);
        }
        if name.eq_ignore_ascii_case(b"french") {
            return Some(Self::French);
        }
        if name.eq_ignore_ascii_case(b"german") {
            return Some(Self::German);
        }
        if name.eq_ignore_ascii_case(b"greek") {
            return Some(Self::Greek);
        }
        if name.eq_ignore_ascii_case(b"hindi") {
            return Some(Self::Hindi);
        }
        if name.eq_ignore_ascii_case(b"hungarian") {
            return Some(Self::Hungarian);
        }
        if name.eq_ignore_ascii_case(b"indonesian") {
            return Some(Self::Indonesian);
        }
        if name.eq_ignore_ascii_case(b"irish") {
            return Some(Self::Irish);
        }
        if name.eq_ignore_ascii_case(b"italian") {
            return Some(Self::Italian);
        }
        if name.eq_ignore_ascii_case(b"lithuanian") {
            return Some(Self::Lithuanian);
        }
        if name.eq_ignore_ascii_case(b"malay") {
            return Some(Self::Malay);
        }
        if name.eq_ignore_ascii_case(b"nepali") {
            return Some(Self::Nepali);
        }
        if name.eq_ignore_ascii_case(b"norwegian") {
            return Some(Self::Norwegian);
        }
        if name.eq_ignore_ascii_case(b"portuguese") {
            return Some(Self::Portuguese);
        }
        if name.eq_ignore_ascii_case(b"romanian") {
            return Some(Self::Romanian);
        }
        if name.eq_ignore_ascii_case(b"russian") {
            return Some(Self::Russian);
        }
        if name.eq_ignore_ascii_case(b"serbian") {
            return Some(Self::Serbian);
        }
        if name.eq_ignore_ascii_case(b"spanish") {
            return Some(Self::Spanish);
        }
        if name.eq_ignore_ascii_case(b"swedish") {
            return Some(Self::Swedish);
        }
        if name.eq_ignore_ascii_case(b"tagalog") {
            return Some(Self::Tagalog);
        }
        if name.eq_ignore_ascii_case(b"tamil") {
            return Some(Self::Tamil);
        }
        if name.eq_ignore_ascii_case(b"turkish") {
            return Some(Self::Turkish);
        }
        if name.eq_ignore_ascii_case(b"yiddish") {
            return Some(Self::Yiddish);
        }
        None
    }
    pub(super) fn stem(self, value: &str) -> Option<Cow<'_, str>> {
        use pagefind_stem::{Algorithm, Stemmer};
        // The remaining five algorithms differ in Snowball 2.2.
        let legacy = |stem: fn(&mut snowball::SnowballEnv<'_>) -> bool| {
            let mut env = snowball::SnowballEnv::create(value);
            stem(&mut env);
            Some(env.get_current())
        };
        let algorithm = match self {
            Self::Arabic => return legacy(snowball::arabic::stem),
            Self::Greek => return legacy(snowball::greek::stem),
            Self::Hindi => return legacy(snowball::hindi::stem),
            Self::Irish => return legacy(snowball::irish::stem),
            Self::Yiddish => return legacy(snowball::yiddish::stem),
            Self::Tagalog => return Some(tagalog::stem(value)),
            Self::Chinese => return None,
            Self::Armenian => Algorithm::Armenian,
            Self::Basque => Algorithm::Basque,
            Self::Catalan => Algorithm::Catalan,
            Self::Danish => Algorithm::Danish,
            Self::Dutch => Algorithm::Dutch,
            Self::English => Algorithm::English,
            Self::Finnish => Algorithm::Finnish,
            Self::French => Algorithm::French,
            Self::German => Algorithm::German,
            Self::Hungarian => Algorithm::Hungarian,
            Self::Indonesian | Self::Malay => Algorithm::Indonesian,
            Self::Italian => Algorithm::Italian,
            Self::Lithuanian => Algorithm::Lithuanian,
            Self::Nepali => Algorithm::Nepali,
            Self::Norwegian => Algorithm::Norwegian,
            Self::Portuguese => Algorithm::Portuguese,
            Self::Romanian => Algorithm::Romanian,
            Self::Russian => Algorithm::Russian,
            Self::Serbian => Algorithm::Serbian,
            Self::Spanish => Algorithm::Spanish,
            Self::Swedish => Algorithm::Swedish,
            Self::Tamil => Algorithm::Tamil,
            Self::Turkish => Algorithm::Turkish,
        };
        Some(Stemmer::create(algorithm).stem(value))
    }
}
