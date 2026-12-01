use std::{env,fs,path::Path};

fn main() {
    let baseline = Path::new("../../src/store.rs");
    println!("cargo:rerun-if-changed={}", baseline.display());
    let source = fs::read_to_string(baseline).expect("read the pinned native store");
    // Only the f65cb176 error-path change, without modifying the baseline.
    let old = "        before_publish(&keys, &changes).map_err(TxError::Commit)?;";
    let fixed = "        if let Err(error) = before_publish(&keys, &changes) {\n            drop(locked);\n            return Err(TxError::Commit(error));\n        }";
    assert_eq!(source.matches(old).count(), 1, "unexpected baseline store");
    fs::write(Path::new(&env::var_os("OUT_DIR").unwrap()).join("store.rs"), source.replace(old, fixed))
        .expect("write the research-only store module");
}
