//! Random server and connection identities shared by standalone services.
pub(crate) fn new() -> String {
    use sha1::{Digest, Sha1};
    use std::hash::{BuildHasher, RandomState};
    let rng = RandomState::new();
    let mut hash = Sha1::new();
    for i in 0..4 {
        hash.update(rng.hash_one(i).to_le_bytes());
    }
    format!("{:x}", hash.finalize())
}
