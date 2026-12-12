# Current-runtime O3 public cache oracle inputs

Preparation only: these sources have not been compiled or executed here. They
are intended for the successor fresh build, not the frozen failed first attempt.

The four files under `support/` and `protocol/script_cache_contract.rs` are
copied directly and without edits from `f7ca67585c30881278bb97f2153fb146707bac0a`.
The same bytes also occur in the old candidate `c75287c8`. They preserve the
original independent 500-entry reference model, pins, exact SHA behavior,
compile/runtime errors, native write prefixes, cross-client/runtime isolation,
SYNC/ASYNC FLUSH, FUNCTION retention and normal store/runtime reopen semantics.
Both RESP2 and RESP3 and all original Memory/Write/Sync variants remain present.

`embedded.rs` exposes exactly:

`cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage`

`tcp.rs` exposes exactly:

`protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage`

`protocol.rs` contains the old `frame`, `message` and `hello` functions verbatim.
Its small server fixture preserves the original argv, connection limit, socket
timeouts, stdout readiness and normal-shutdown test. It replaces the Cargo-only
executable locator with a required absolute `NAZO_SERVER_UNDER_TEST`, and arms
the existing kill/wait Drop before reading/parsing stdout. It creates no nested
session. The test controller owns the whole process group and its outer budget.

## Link once in each fresh target

Use the same Rust 1.100.0 compiler and checked-in default-release runtime as that
arm's server. While its actual rlibs still exist, invoke rustc with:

```text
--test --edition=2024
-C opt-level=3 -C lto=thin -C debuginfo=1 -C codegen-units=1
--crate-name pr158_cache_embedded_oracle <absolute>/embedded.rs -o <retained ELF>
```

The Embedded crate needs `--extern` entries for `nazo_state`, `nazo_state_server`
and `sha1`. The TCP crate uses `--crate-name pr158_cache_tcp_oracle`, `tcp.rs`,
`nazo_state_server` and `sha1`. Both need the actual arm's `-L dependency=...`
directories for transitive runtime crates. No serde_json or libc is directly
required by these oracle sources.

Select each dependency from the actual server-library rustc invocation and map
its `--extern` `.rmeta` to the same Cargo artifact's `.rlib`; select the actual
server-library artifact itself for `nazo_state_server`. Do not select globally
by crate name: host and target artifacts may coexist. The P/N oracles must link
their own measured runtime rlibs, never the other arm or a separately rebuilt
library. Record actual argv, all selected library paths/bytes/hashes, features,
profile, source-input hashes and final oracle ELF hashes, then retain the oracle
ELFs before deleting either target. There is no Cargo invocation in this source
package and no build fallback in its later consumer.

## Execute as correctness, separately from D12 samples

For each retained oracle, first run `--list --format terse` and require its exact
name to occur once, with no duplicate/ignored substitute. Then run:

```text
<oracle ELF> <exact name above> --exact --test-threads=1 --nocapture --color never
```

Bind `NAZO_SERVER_UNDER_TEST` to that arm's hashed retained server for TCP, and
set `TMPDIR` to a fresh controller-owned directory for both. Preserve the old
public-oracle outer bounds (120 seconds for listing, 600 seconds per exact),
raw output, exit status and source/ELF hashes before and after. The body itself
retains the original five-second normal shutdown check. Keep normal oracle
runtimes and their data separate from every later fresh D12 cell.

Passing results can fill a new, explicitly bound current-source O3 qualification.
They do not rewrite old D receipts or retroactively pass a failed build, and
they are not performance windows or proof of power-loss/crash durability.
