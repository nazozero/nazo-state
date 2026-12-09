use super::invalid;
use rust_stemmers::{Algorithm, Stemmer};
use std::io;

pub(super) fn stemmer(language: &str) -> io::Result<Stemmer> {
    let algorithm = match language.to_ascii_lowercase().as_str() {
        "arabic" => Algorithm::Arabic,
        "danish" => Algorithm::Danish,
        "dutch" => Algorithm::Dutch,
        "english" => Algorithm::English,
        "finnish" => Algorithm::Finnish,
        "french" => Algorithm::French,
        "german" => Algorithm::German,
        "greek" => Algorithm::Greek,
        "hungarian" => Algorithm::Hungarian,
        "italian" => Algorithm::Italian,
        "norwegian" => Algorithm::Norwegian,
        "portuguese" => Algorithm::Portuguese,
        "romanian" => Algorithm::Romanian,
        "russian" => Algorithm::Russian,
        "spanish" => Algorithm::Spanish,
        "swedish" => Algorithm::Swedish,
        "tamil" => Algorithm::Tamil,
        "turkish" => Algorithm::Turkish,
        _ => return Err(invalid("ERR unsupported search language")),
    };
    Ok(Stemmer::create(algorithm))
}
pub(super) fn lowercase(term: &[u8]) -> Vec<u8> {
    std::str::from_utf8(term).map_or_else(
        |_| term.to_ascii_lowercase(),
        |s| s.to_lowercase().into_bytes(),
    )
}
pub fn default_stopwords() -> Vec<Vec<u8>> {
    b"a is the an and are as at be but by for if in into it no not of on or such that their then there these they this to was will with".split(u8::is_ascii_whitespace).map(<[u8]>::to_vec).collect()
}
pub(super) fn stem(stemmer: &Stemmer, token: &[u8]) -> Option<Vec<u8>> {
    let s = std::str::from_utf8(token).ok()?;
    let stem = stemmer.stem(s);
    (stem.len() >= 2).then(|| [b"+".as_slice(), stem.as_bytes()].concat())
}
