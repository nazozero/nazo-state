# Session E: completed scalar-cosine semantic and cluster evidence

This package preserves two completed jobs from research workflow run
[48795292195](https://github.com/nazozero/nazo-state/actions/runs/48795292195),
attempt 1, workflow head `55bae966ce097f0d35f251edc27768e65172ee9f`, tree
`6f9bf61a582559743c0798015586e25cb31d75b0`.

The only measured source pair represented here is the original scalar-norm
candidate: baseline `1395340ae7d4c9235f27a489a42c68c9feec4766` to candidate
`5699fc94e7710cb2545d1ae94d2f4383583ff3f3`. The single-node job from this run was
still in progress when this package was prepared and is deliberately pending.
The later in-place query-normalization source `8aa3052c…` is a separate
hypothesis and source pair, with no results in this package.

## Completed conclusions

The optimized semantic job **150018714183 succeeded**. The actual core test
artifact and verbose compiler command agree on Rust 1.100.0, opt-level 3,
LTO off, codegen-units 128, debug 0, test mode, and the eight core features.
The compiler artifact path is bound to the actual libtest execution.

There are **59 distinct executed Search tests, all successful**, including all
five new cosine tests and all five inherited vector-selection tests. None was
ignored. The 175 filtered non-Search tests are not counted as executed. All
2,420 tracked source-file records agree before and after, and all 44 declared
raw stream byte/hash receipts were independently verified. The test ELF was
excluded by the workflow; its recorded identity is retained, but the reviewer
does not claim to have rehashed that excluded ELF.

The cluster job **150020518536 failed at the declared AA gate**. Both complete
O3 product builds and all four source/case preflights succeeded. The 16 AA
windows all completed and cleaned up successfully; **zero AB windows started**.
No compiler, child-process, protocol-response, or experiment-script failure
preceded the gate rejection.

| Same-baseline AA median B/A | d16 | d256 | Inclusive gate |
| --- | ---: | ---: | --- |
| Throughput | 1.0494549293 | **1.0863900860** | 0.95–1.05 |
| Three-server CPU per operation | 1.0350081501 | **1.0595284853** | 0.95–1.05 |
| Server plus client CPU per operation | 1.0426545757 | **1.0594165785** | 0.95–1.05 |
| Sample P99 upper bucket | 0.9818469579 | 0.9455663107 | 0.85–1.15 |

The bold d256 values rejected the entire panel. The d16 throughput ratio passed
with a narrow margin; this does not authorize salvaging a d16-only AB panel.
These are ratios between the same frozen baseline binary, not candidate
performance comparisons. This evidence supports **no cosine performance
improvement or regression conclusion**. There was no retry, parameter change,
outcome trimming, or AA-bias subtraction.

## Independent checks

The reviewer streamed all 536 original cluster ZIP members to EOF, checking
CRC and computing SHA-256, including the four ELF members without extracting or
executing them. Both server and linked-driver bytes match their frozen build
receipts. All six actual product compiler commands, feature closures, source
snapshots, and the separate actual-profile fences were checked.

All 20 fresh-cluster lifetimes were checked against the raw start/stop traces:
each prior cluster's processes were joined before the next cluster began. The
reviewer compared all **480 traced complete preflight query responses** to their
frozen frames, including the 96 initial both-source/case observations. The
balanced case/role/repetition schedule, every raw histogram, CPU tick delta,
RSS/PSS aggregate, and all untrimmed paired medians agree with the saved results.

The 16 timed AA windows contain **57,223 operations over 80.008638532 seconds**.
d16 windows contain 4,004–4,638 samples; d256 windows contain 2,837–3,255. Every
window is below the fixed 10,000-sample P99 interpretation floor. These tails
cannot establish a stable tail-latency improvement. Timed responses were checked
by the frozen harness on each query but were not individually logged; no claim
of independent replay of every timed response is made.

CPU covers each of three primary processes, their sum, the Python client, and
their combined cost. Memory values are before/after RSS/PSS snapshots, not peaks.
The original observer skew, CPU tick resolution, client overhead, loopback
network scope, and unavailable peer-only byte counter remain in the full
non-ELF evidence. No cross-node byte estimate is manufactured.

## Artifact identity and retained contents

| Original GitHub artifact | ID | ZIP bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Optimized semantics | 16527024995 | 399,474 | `be31243793caca50f6dc99917f39f3f57a139b94a3c9383bb719ed9568c718a1` |
| Cluster performance | 16528686179 | 58,136,123 | `16926107d21b4813acaa9a6a420cf369416b58a18bffa294887388570f2e840b` |

`artifacts/semantic-original.zip` is the original semantic artifact byte for
byte; all 45 members are non-ELF. `artifacts/cluster-nonelf-members.zip` is a
**new derived archive**, not the original GitHub ZIP. It retains all 532
non-ELF members unchanged. Its SHA-256 is
`5dee80256513fc1623094742b25342a5830881ac4b449458bcdb4c8e8173f680`
and its size is 3,880,558 bytes. The four omitted product ELFs have complete
original size, compressed size, CRC and SHA-256 records in
`manifests/cluster-original-artifact-members.json` and
`manifests/derivation.json`.

The package also contains the raw completed-job logs, log hash receipts, exact
run/job/artifact metadata snapshots, independent review outputs, and the review
programs that produced them. The original full-archive review programs are
preserved byte for byte. The portable cluster entry below adapts their input
layout without changing the reviewer's source, numeric functions, or checks.

Run `python3 verify_package.py` to verify the durable package file manifest and
every retained archive member against the original member hashes. This command
does not compile or execute any product or archived harness. The complete raw
ZIPs remain in the original scratch audit directory until publication is
confirmed separately.

Run `python3 verify_cluster_portable.py` to independently recalculate all 16 AA
windows from the compact archive. The entry checks all 532 retained member
hashes, copies the unchanged trusted independent reviewer into a temporary
layout, and compares its entire recomputed report to the original review.
Source identities, actual compiler profiles, response frames, cluster lifetime
ordering, histograms, CPU/RSS/PSS calculations, schedules and paired medians
retain the original checks. The temporary legacy archive filename is an I/O
alias for the derived archive; it does not claim the original ZIP's identity.

The portable check **rehashes zero excluded ELFs**. It binds their four prior
full-stream SHA-256 receipts from the original all-member manifest to the build
and process records, and labels that evidence boundary explicitly. Its saved
receipt is `reviews/cluster-portable-review.json`; `--output /path/to/result.json`
can save a fresh receipt without changing any original audit. Neither entry
executes an archived harness or product.
