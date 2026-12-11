# Independent on-demand resource evidence audit

**Status: verified**

Candidate: `c75287c813c0bd89055128c993192cf76de910c5`; tree: `51d8cd635cafd775f97609b33b158a21bdb2473c`.

Checks performed: 857; findings: 0.

This audit reads raw evidence and native Git objects. It does not run the product or either retained ELF.

## Observed scope

- Eleven named normal exacts passed once each.
- One same-source negative reached the unique stopped-dispatch assertion; only the 98-byte STOPPED permission check was removed.
- Both actual Linux test ELFs and native O3/ThinLTO/debug1/CGU1 compiler identities were retained and independently checked.
- All recorded production/test input byte hashes matched the immutable native Git tree.
- Normal source restoration preceded execution of the preserved normal ELF.
- The stopped-before-dispatch and real failed-SAVE recovery observations matched the independently stated resource contracts.

## Boundaries

- No throughput, latency, or memory improvement is established by these correctness tests.
- The check/spawn shared-mutex order is a source argument. The test does not observe every concurrent shutdown interleaving.
- Raw runtime rlibs are not retained by this artifact; their producer hashes are not relabeled as independently recomputed bytes. Cargo identity and fresh reuse are checked separately.
