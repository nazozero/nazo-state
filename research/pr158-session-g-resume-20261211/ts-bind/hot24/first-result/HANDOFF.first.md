# First Hot24 original audit — HOLD, source evidence incomplete

The original run is 48856166807, job 150234400138, active study 89db6ef4… .
The previously published reader freeze is 61bbd027… and the launcher is
d3bebf62… . The once-downloaded original artifact is 16564281902,
516,496,450 bytes, SHA-256
`e86994ed5b56cca516c1f1719df46439da9c2e97b28aa1b949363965c2b07ff8`.

The first audit ran once at 20:06:03–20:06:56 UTC. It returned **exit 1**, without
timeout, after **2,118,873 checks**. The original report, stdout, stderr, launch,
completion and new source cache are unchanged. No parser correction, automatic
retry, product execution or second ZIP read has occurred.

## Observed evidence

- All **110,562 original members** reached EOF once and passed the original
  inventory, CRC and byte hash checks. The compressed archive identity passed.
- The study source identity was verified. The native source pass reused 2,722
  previously verified blob digests and hashed only 29 new blobs, totaling 2,751.
- The source/build gate stopped on
  `producer compiler view agrees with independent original argv parse`.
  Neither arm completed its full compiler/ELF binding. The archive has seven
  body members; their relationship to the eight declared logical aliases and
  actual executable identities is **not yet established** by the full gate.
- Because that source gate failed, the independent functional layer and final
  schedule/classification layer did not run. These are unknown, not passed.
- The original command union contains 1,736 starts and 1,736 completions, with
  no original process failure. That count does not substitute for the uncompleted
  full process-isolation proof.

## Numerical evidence retained, conditional on missing gates

The separate metrics reader reported zero arithmetic verification errors for
540 present observations: 24 AA stages and 21 AB stages. Every present numerical
and sampling observation passed its corresponding calculation checks. Source
and functional prerequisites remain unknown for all of them.

| Cell | Original observation | Result |
| --- | --- | --- |
| 15 | Two-node Memory, MRANGE aggregate AA | Coordinator PSS ratio 1.056518603, outside 0.95–1.05; own AB skipped. |
| 16 | Two-node Memory, MRANGE LATEST AA | Coordinator PSS ratio 0.936978221 and several peer/combined RSS/PSS ratios outside their AA intervals; own AB skipped. |
| 17 | Two-node Memory, large regular MRANGE AA | P99 ratio 0.768649894, below the AA lower bound 0.85; own AB skipped. |
| 11 | TCP Sync KV SET AB | P99 ratio 1.161908657, above 1.15. |
| 21 | Two-node Write, large irregular MRANGE AB | P99 ratio 1.155388765, above 1.15. |

The AB rows are numerical adverse observations, **not fully eligible performance
conclusions**, because their source/function gates remain open. The two-sided AA
rule applies even when a difference points in the favorable direction. All
small adverse medians and every original pair remain in the first report;
`summary.first.json` contains the complete 24-cell stage overview and pointers.

## Necessary next step

Static source inspection identifies a possible representation mismatch:
the frozen producer's `effective_codegen` view includes only `-C` options with
`=`, while the independent reader also gives supported bare Boolean options
their actual `yes` semantics. A legal bare `linker-plugin-lto` could therefore
disagree with the producer's abbreviated view. This is a hypothesis until the
specific original compiler receipt is checked.

The first serialized report does not contain those original rustc JSON bytes;
the small-member cache was process-local. Any necessary narrow original-member
access or corrected continuation must be coordinated explicitly, preserve this
first failure and remain distinguishable from it. No threshold, roster, frozen
product, producer, or numerical observation may be changed to obtain a pass.

The full 20,312,006-byte first report remains external and reproducible from the
original artifact. Its SHA-256 is
`83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8`.
This handoff makes no adoption recommendation beyond retaining **HOLD**.
