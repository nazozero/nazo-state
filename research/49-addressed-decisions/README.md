# Explicit address control for issue 49

This executable control stores a 16-byte store identity, a 4-byte home address and a 4-byte IEEE CRC-32 in each selected image. Reproduce with Linux, Rust 1.100.0 and `cargo +1.100.0 test --offline --locked --release --all-targets`. The `shape` example accepts a new directory name on tmpfs and counts actual application image lengths. The following revision of this research branch compares a bound-address checksum and supplies the model, fault domains, receipts and final decision.
