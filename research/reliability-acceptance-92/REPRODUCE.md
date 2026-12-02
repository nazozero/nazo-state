# Draft 92 acceptance evidence

Frozen object: `3c439011f05ada6fac7a11abcede1ac4f17c712d`. This branch changes acceptance evidence only. The original main, implementation, PR head and measured ELFs remain unchanged. No new researcher or backend.

## Inherited evidence, not rerun

Author: 220 panel processes, 18 diagnostics, 19 fault controls, 5 RESP controls and final push/PR CI at the frozen commit. `audit_evidence.py` rechecks the frozen Git blobs, 181-file manifest, measured-source archive, process identity, counts and paired results without rerunning benchmarks.

```sh
python3 research/reliability-acceptance-92/audit_evidence.py --archive /path/to/wc-measured-elf-source.tar.gz
```

Archive is the authenticated Draft release `c-write-contract-ce422b4`, SHA-256 `bf48e30c43d89aea28f6ad50bdc821da80b7572c9f6fe055e1ffc953f089c6f6`. See the existing author's REPRODUCE.md for original 238 commands; do not repeat the matrix for this review.

U's independent 68-process performance panel, nine P50 witnesses and maintenance controls are fixed at `6fe11ad23aa1f4e358505d96da06a9dda0416ab2`, `research/u21502/`. Its same-ELF short-window controls and six-pair Sync panels are used separately from this branch's new correctness controls. The U report contains all absolute values and adverse rounds; no cross-host absolute comparison is made.

## Five additional deterministic controls

Linux x86_64, Rust 1.100.0 / Edition 2024. The harness is a separate crate against an unmodified Git archive; all shared dependency versions/checksums match the frozen root lock. The LD_PRELOAD probe only pauses at actual write/fdatasync/directory-fsync entry, then executes the real system call. It does not fake success. These are concurrency/fault controls, not benchmark measurements.

```sh
git archive 3c439011f05ada6fac7a11abcede1ac4f17c712d -o /tmp/frozen.tar
mkdir /root/accept92-frozen
tar xf /tmp/frozen.tar -C /root/accept92-frozen
cp -r research/reliability-acceptance-92/control /root/accept92-control
cd /root/accept92-control
cargo +1.100.0 build --release --locked
cc -shared -fPIC -O2 hold.c -o hold.so
python3 run.py --binary target/release/reliability-control --probe hold.so --out /root/accept92-controls-fresh
```

Each output directory must be new. Preserve failed attempts. `results/controls.json` includes all events, kernel wait observations, prefixes, inode identities and reopen results. Each successful case is SIGKILLed after the final stable confirmation, copied before first reopen, then verified on its own copy. This is a process-crash control, not proof of physical power loss or arbitrary corruption detection.

1. Write: pause transaction payload after its frame header; same-key atomic read reaches futex wait; distinct-shard read progresses; prefix/ACK cannot advance; after release both keys read the new value.
2. Sync: pause actual fdatasync; same-key atomic read waits and distinct-shard read progresses; no ACK before release; both keys then change together.
3. Completed prefix: hold a real barrier; a new writer reaches futex wait; another receipt still captures the previous completed prefix. After release both fixed receipts succeed; after writer success a new receipt advances.
4. Barrier first: hold real fdatasync; checkpoint reaches futex wait; a cold read also waits after checkpoint takes all shard guards; release, replace inode, append new work, sync the old receipt and a new receipt.
5. Checkpoint first: pause directory fsync after rename; another barrier reaches futex wait; after release its successful fdatasync targets the new inode, not the retired file. Then append and test old/new receipts.

The harness verifies three actual distinct shard indices using the ordinary secure hasher and diagnostic key; this is solely deterministic fault placement, never a performance comparison or weakened hash. Each named competitor thread emits its TID before entering the API. Blocking is observed through `/proc/.../syscall` (x86_64 futex wait), rather than inferred from sleep or an unobserved spawned thread.

Raw WAL images, exact ELF, probe, harness/lock and all three attempts: authenticated Draft release asset `accept92-controls-evidence.tar.gz`, SHA-256 `4af447492bf4546948b8a79d4b0afa8c418db6276c9af4c4ceb7b65c9d3e86c6`. Archive contains tiny test WALs and the actual executable; no binary is embedded in this report. Runtime identity is `results/control-identity.json`.

Two harness-only failed attempts are retained. Attempt 1 stranded text buffered behind a selector; raw FD reads fixed the driver. Attempt 2 incorrectly required a visible kernel symbol in `wchan`, which this guest masks as `0`; `/proc/.../syscall` exposes the real futex wait. Neither attempt established an engine failure or pass. The final harness and all five successful controls are unchanged after execution.

## Independence and limits

This Codex context previously authored the candidate. The evidence re-accounting and controls are fresh execution, but do not establish independent author identity. U's separate performance review and V's independent correctness review must be identified separately. Do not relabel source inspection, S's semantic signoff, finite models, CI, SIGKILL or synthetic suffix loss as hardware power-loss certification.

`inherited/S-CONTRACT.md`, `S-HANDOFF.md` and `S-prefix-oracle.py` are original downloaded artifacts. The later `S-prefix-addendum.md` supersedes the admitted-next_ticket assumption for this candidate: a completed prefix is the intended minimum. Do not run the old model unchanged to reject the newer public contract.

Memory/Sync regressions, missing P50 in original ELF, sample gates, service blocking and lack of fully matched external-competitor timing remain reportable limitations.
