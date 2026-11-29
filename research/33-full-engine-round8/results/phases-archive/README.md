# Original diagnostic records

`campaign.tar.xz` retains the exact original manifest, receipt, ledger, CSV, canonical gzip and every immutable per-job gzip. `ROUNDTRIP_CHECK.json` lists all original file SHA-256 values and records the actual extraction-and-byte-comparison check.

Extract into a **new empty directory** with `tar -xJf campaign.tar.xz -C /path/to/new-directory`. No original measurement or source file is overwritten. Compare every restored file to the index before rerunning its independent audit. The ELF itself is not bundled; its exact source/build/hash identity remains in the unchanged `BUILD_RECEIPT.json` and `PLAN.json` copies. The original source files and auditor dependencies are retained in the research repository.

The manifest scientific fields are bound to the passed audit, plan and build receipt. The manifest file hash records its bytes at archiving time; the earlier auditors did not bind every unconstrained metadata byte, so this is not retroactive proof of those bytes.

These are diagnostic observations. Their throughput and sampled tails are not normal performance claims. The original independent audit is copied unchanged alongside the archive.
