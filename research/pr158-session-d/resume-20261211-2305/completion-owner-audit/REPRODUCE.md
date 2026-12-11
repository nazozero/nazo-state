# Reproduce the owner evidence audit

Download artifact16544687584 from GitHub Actions run48824654121. The expected ZIP and ELF bytes/hashes are in REPORT-OWNER.md. Fetch commits4d0983a11b13c712d1c150a6ba04c980fc81a741 andd5d228eece661e71526b4154a62ac390d3458260 with native Git; the auditor reads immutable Git blobs and never reconstructs a checkout from the artifact.

```sh
python3 audit_owner_maintenance.py --repo /path/to/nazo-state --archive /path/to/completion-owner-48824654121.zip --provenance-dir . --output independent-rerun.json
```

The portable wrapper replaces the first auditor's machine-specific paths and unpublished local commit with the published remote commit of the identical tree. Its audit function AST is unchanged apart from that source-reference name. The original278-check receipt remains separately preserved. This re-executes an evidence reader, not the product tests or the performance study.
