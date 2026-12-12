# Composition acceptance checkpoint

- Product source: `3737fc35c8efe0d2ec1b2baa2989c8ba59e11959`, tree
  `ad1ba607171d26c909f746cb6d6ece449edf5fd8`, src
  `6f0fa0b871539d4f67d80412da77d8819231b437`.
- Correctness source CI: `48983936068`, 16 success/two original skips;
  O0/debug2 correctness only, never default-release performance acceptance.
- First stock producer: `97764df00d520f61beedd7202b8f2ca41bf16393`, tree
  `4b2ebda5e8f20168f338c7b212092a98ca87fe44`; original 29-input digest
  `0ab2b48770a651e95baaae2f7632bffc04f284b4ab1ecca307224d601710d77b`.
- Current artifact: run `48987863818`, artifact `16623387104`, 479766822 bytes;
  ZIP SHA256 `cdb16bedf055f767c21310f7f8ba6446ea9997165637bbec0d222a1021e75146`.
  Receipt member SHA is first-use observed unless separately known.
- Legacy run: `48827667082`, actual producer `d8df4941`, attempt 1.
  Main artifact `16550829399`; API `16552380400`; fixed ZIP digests are in
  the unchanged configuration. Main manifest SHA remains
  `3058eb349e3ca2dec285b01c1ebadc114f50fe1ffea87d6e57ea5a1a8341436a`.
- Consumer: first producer/map independent from consumer inputs; strict
  joined one-command ZIP consumption and full digest before extraction;
  first-use records retain bounded observed headers even on reader failure.
  Original d8df ten-file harness and recovery source checked against Git;
  full cross-arm compiler/driver contract restored. The original workflows
  and all frozen R2 files remain byte-identical; no second product build.
- First consumer: `8e0c7120c69ef73cf2fb9577405cda39a27c7b30`, run
  `48991660319`/job `150687407208`; new result artifact `16625174244`,
  12168806 bytes, ZIP SHA256
  `ae019a1d6bfcbdc5beeed99076460c7b61a709f717b17343378ed9b4d3d6aea6`.
  Existing summaries: 176 Memory +152 Write +152 Sync +26 large =506 AA,
  API/AB zero. Native Sync GET v32/p16 AA time target failed. Large AA
  block 3/native Write mixed50 v4096/p16/baseline_a stopped before launch
  at the 4 GiB +512 MiB free-space gate; prior last sample free4229042176 B.
  Owner exit1, no timeout/interruption, quiescent. Original outcome preserved.
- Repair: local global adapter archives successful-window evidence and WAL
  hashes, then checks/removes only that window's own temporary directory.
  Frozen R2 and original measurement files remain unchanged. Failure storage
  still waits for the original outer-quiescence boundary; archive/cleanup
  errors propagate. No product, timing or qualification rule change.
- Gates: `source_build_enabled=false`; all new build/consumption/measurement
  execution HOLD. The original external REVIEW and all old result records
  remain unchanged; they do not authorize this new controller.
- Fixed measurement scope: original five panels/70 cases/max1120 windows,
  five AA before eligible AB, four pairs per phase, one 3600-second owner per
  phase, same coordinator and lock. Existing recovery ELF targets the new
  server before timing. No automatic adoption; no old candidate 7b selected.
- Repair validation: four small file/entry controls PASS (0.009s), command
  `python3 -B -m unittest discover -s tools/research/pr158_composition_acceptance -p test_cleanup.py -v`.
  Local log `/tmp/pr158-composition-cleanup-controls-r1.log`, SHA256
  `25195bfb994f3de30f4156f65e7a9da7b31709a738bb090d595b7bd88f17b245`.
  No product compile/execution, measurement, artifact download or cleanup of
  any prior experimental storage.
- Next: independent review and root-only archival push with `[skip ci]`.
  Any later comparison needs a separately reviewed plan and actual-host AA;
  the original 506 AA cannot qualify a new host/coordinator. Do not rerun
  the original matrix or mutate its evidence as part of this repair.
