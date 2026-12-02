# 22004 final checkpoint

Decision: reject production adoption; retain main 1be418ac. End gather-write.
Runtime candidate 960592ad329896634866ee1e3a3258058ad00b1b.
Issue #97, Draft #98; no merge. No production changes after this runtime freeze.

Completed: 184 processes/92 pairs, 8 syscall controls, 3 real-kernel selection
boundary faults, library controls and complete runtime push/PR CI. Four Write
throughput medians improve, but Sync P99 1.141420 and Write 4KiB/4 PSS 1.060173
fail necessary gates. Timed Sync throughput 0.949878 is retained separately.
Final report, all adverse rows, exact ELF hashes, source manifest and reproduction
scripts are fixed alongside this checkpoint. Historical C/U/V objects unchanged.

No follow-up experiment is needed to reach this decision. No new optimization,
no expanded matrix, no new researcher. Hand off the immutable evidence to 当前研究方向.
