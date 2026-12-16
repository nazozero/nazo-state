# Search stemming algorithms

For 23 languages the optional pagefind_stem 0.2.0 crate has identical generated
algorithms and runtime (only the generator banner and import paths differ).
Arabic, Greek, Hindi, Irish and Yiddish differ. Keep those five here with their
runtime because the crate does not export its Snowball environment. Do not
upgrade to a different algorithm revision without checking token compatibility.

These files are generated Rust, using the Snowball 2.1.0 algorithms and Rust
runtime at revision `4764395431c8f2a0b4fe18b816ab1fc966a45837`. That is the
Snowball revision used by the Redis Search 8.12.1 reference. The upstream
BSD license is retained in `LICENSE`.

The normal Cargo build compiles these Rust files directly. It has no C compiler,
C library, FFI, network, or source generation dependency for stemming. Fixing the
algorithm revision is necessary because later Snowball versions change visible
stemming results, including the Dutch algorithm.

To regenerate, check out the revision above in a separate copy of
`https://github.com/snowballstem/snowball`, build its `snowball` generator, then run
`python3 tools/generate_search_stemmers.py --source /path/to/snowball` from this
repository. The script checks the source revision and preserves generated code
apart from Rust module imports. Generated files are excluded from rustfmt.

`../language.rs` selects the algorithm. Malay uses Indonesian. Chinese uses
token segmentation rather than Snowball. The separate `../tagalog.rs` implements
the reference's Tagalog affix and reduplication behavior in Rust; the reference
adds that algorithm outside its upstream Snowball revision.
