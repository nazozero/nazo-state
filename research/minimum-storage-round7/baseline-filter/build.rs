use std::{env, fs, path::PathBuf};

fn main() {
    let source =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../../src/store.rs");
    println!("cargo:rerun-if-changed={}", source.display());
    let mut text = fs::read_to_string(source).expect("read frozen Baseline source");
    // Six equality predicates, with no layout/API/lifetime/synchronization change.
    // Fail on upstream source changes rather than silently testing another patch.
    let edits = [
        (
            "|e| e.key.borrow() == self.query",
            "|e| e.hash == self.hash && e.key.borrow() == self.query",
            1,
        ),
        (
            "|e| e.key.borrow() == key",
            "|e| e.hash == hash && e.key.borrow() == key",
            1,
        ),
        (
            "|e| e.key == key)",
            "|e| e.hash == hash && e.key == key)",
            1,
        ),
        (
            "|e| e.key == keys[i]",
            "|e| e.hash == hashes[i] && e.key == keys[i]",
            1,
        ),
        (
            "|e| &e.key == keys[i].as_ref().unwrap()",
            "|e| e.hash == hashes[i] && &e.key == keys[i].as_ref().unwrap()",
            2,
        ),
    ];
    for (before, after, count) in edits {
        assert_eq!(
            text.matches(before).count(),
            count,
            "changed source: {before}"
        );
        text = text.replace(before, after);
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("filtered_store.rs");
    fs::write(output, text).expect("write generated Baseline ablation");
}
