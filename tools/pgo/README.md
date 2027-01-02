# Native server release with profile feedback

Run `cargo xtask pgo` from a clean checkout on a Linux x86-64 GNU builder
with the repository's Rust toolchain and matching LLVM tools. Native training,
profile merging, relinking and verification run without Python or Redis. Allow
loopback TCP and enough disk for two clean release builds plus a linker archive.
Pin Rust and the system image when comparing builds. Training counts depend on
scheduling, so compare the resulting binary's SHA-256, not just the source tree.

```sh
rustup component add llvm-tools-preview
cargo xtask pgo
```

* The native path builds the locked server with its default features (including `disk`) and
  the legacy layout script disabled. It runs isolated in-memory and persistent servers on
  ephemeral loopback ports. No external database or production data is used.
* The repeated pipeline mix has weight 16. Startup, compact and promoted
  collection lifecycles, a light sweep of data commands and short pipelines
  with `appendfsync no`, `appendfsync always`, `disk` and `tiered` each have
  weight 1. Each persistent server
  uses a private temporary directory. The collection workload includes FP32, Q8
  and binary vector inserts, similarity searches and first graph links.
  The sweep encodes the [native command scenarios](../command_cases.json)
  with the server's RESP codec. Every request must succeed during training
  and again on the final binary. Protocol checks independently verify the
  expected results. The trainer reads only scenario names and request arguments.
* P1 uses merged LLVM profiles and linker call graph sorting. Pass
  `--p1` to stop there. P2 uses the highest instrumented block count as a
  frequency estimate. Three extra runs guide only the final link. They cover
  point reads and writes, then the same four-client writes in memory and
  with `appendfsync everysec` and `ack-after-write no`. Grouping the shared
  code before the extra WAL code keeps both close to startup without
  interleaving bulk operations. The broader workloads follow.
* On Linux, P2 also checks which executable pages the training processes
  map at startup and during those four-client writes. Five temporary links
  keep the profile order and vary the placement of unranked Rust functions.
  Only symbols on resident pages in every trial qualify for promotion.
  This reduces the influence of neighbouring pages mapped by the kernel.
  Page presence is not an instruction count. The builder reads only its own
  child processes' maps and present bits from procfs. No elevated privileges,
  tracing agent or server changes are required. If pagemap is restricted,
  the build logs that fact and retains the LLVM profile order.
  It replays the current LLD inputs and checks the address order of all
  selected distinct symbols. No symbol file is needed in the checkout.
  The layout writers send all four batches before draining any replies.
* Missing llvm-nm or failed order verification falls
  back to P1 with diagnostics. Layout-only startup and shutdown timeouts
  also fall back to P1. An unexpected server exit, bad PING reply or command
  error fails the release. Required profile training and the final smoke
  test never use this fallback. Both paths run the data sweep on the final
  executable before replacing `target/official/nazo-state-server`.
  Temporary profiles, link inputs and symbol names are discarded on exit.
  A failed run may leave an older official binary. Check the exit code and
  output path before packaging. Strip a copy if desired.

The default output is `target/official/nazo-state-server`. Pass `--out-dir DIR`
to stage the executable elsewhere. Use a clean Cargo configuration without
hidden flag or linker overrides. An explicit PGO build fails on unsupported
hosts or when rust-lld or llvm-profdata is missing.

## Command coverage

When adding a data command, put a successful example in the appropriate
scenario, after its setup writes. Use strings for text and arrays of octets
for binary arguments. The native service checks run the same sequence over
RESP2 and RESP3 and compare the final reply with `expect`.

Run `cargo test --locked -p xtask sweep` to check coverage against the server's
[command catalog](../../crates/nazo-state-server/src/commands/catalog.json).
The same check runs in workspace CI and before replay. It lists missing
examples by name. Subcommands with their own data category count separately,
so an example for `XGROUP CREATE` cannot cover `XGROUP DESTROY`. Families
classified only at the root, such as `FT.CURSOR`, count once.

The sweep includes nonblocking `XREAD` and `XREADGROUP`. It excludes admin,
dangerous and blocking operations, connection control, scripting, transactions,
Pub/Sub and module diagnostics or transfers. Coverage counts command identities,
not every option or execution path. No PGO-specific command list, generated
request file or Python interpreter is needed.
The Redis differential suite retains its separate error and boundary cases.

## Distribution

Run `python3 -B tools/pgo/release.py` with Python 3.12+ to build the archive
and license notices. This packaging command invokes the native xtask where
supported. It uses standard Cargo with diagnostics for cross builds,
unsupported hosts, custom linker or flag overrides, or missing rust-lld or
llvm-profdata. Select a target via `--target TRIPLE` or `CARGO_BUILD_TARGET`.
Every server variant includes `disk`, including the TLS binaries and the
32-bit targets that omit Vector Set and Search. Distribution checks reopen
one store in `disk`, `tiered` and then `disk` mode using the unpacked binary.
Default server builds accept [disk and tiered configuration](../../docs/operations/server.md#disk-and-tiered-storage).
The embedded crate keeps file-backed storage opt-in.

For TLS, add `--tls` and use the separate archive in `target/official/tls/`.
On native Linux x86-64 PGO builds install `nazo-state-server` and
`nazo-state-server-tls` together in a trusted, read-only directory. Start
`nazo-state-server` for both modes. It serves TCP directly, including with
a plaintext configuration file. Only TLS directives cause it to replace
itself with the companion using the original arguments. The companion
requires TLS on this handoff. Missing files or invalid credentials stop
startup. Cross builds and the ordinary Cargo fallback ship a single
binary which also maps the provider on plaintext startup.

After a successful default build, distribute the printed archive in
`target/official/nazo-state-server-<target>.tar.gz`. Both PGO and standard
Cargo fallback builds package the current executable, `LICENSE` and
`THIRD_PARTY_NOTICES`. Do not publish an older archive after a failed build.
Running `cargo build --release` directly does not package a distribution.

`notices.py` resolves the locked default server graph for the selected target,
including build dependencies. It collects the crates' license and attribution
files, groups identical texts and adds notices for bundled algorithms and data.
The graph is conservative and includes build tools that may not be linked.
New license expressions and missing texts require review. Run
`python3 -B tools/pgo/test_notices.py` after changing dependencies.

The single-file TLS build uses `--single-tls` and writes to `target/official/single-tls/`.

Three published crates omit their MIT text. The copies in `licenses/` come from
the bundled `diskann-wide-0.64.0` notice,
[i_key_sort 0.10.3](https://github.com/iShape-Rust/iKeySort/blob/10a9a72f0cdae785dd2185896eed138b09945515/LICENSE)
and [pagefind_stem 0.2.0](https://github.com/CloudCannon/pagefind/blob/71c7a7d20f87c03ad67f4cbb50ce60bfc1900580/LICENSE).
Review these sources when updating either crate. The Snowball notice also covers
the generated stemming algorithms in `pagefind_stem`.

Release jobs use `--distribute PLATFORM` to stage the built executable and notices directly into the public archive. A compile or link failure stops the build. Use `--p1` to explicitly skip linker capture.
