# Reopening a legacy typed directory through an application schema change

This fixture created a real legacy `DurableStore<u64, String>` on ext4 at `fa058c81`. Separate processes exported with the original application schema, imported to a new directory with the adoption runtime, and verified the destination after reopening. Four of the five known keys had prior operations. The fixture checks a present empty string with permanent lifetime, a future expiry with Unicode, newline and NUL in the value, and three absent keys (deleted, expired and never written). The destination verifies the exact original UTC deadline, typed value and little-endian raw key after its checkpoint.

During export the old process opens its existing directory with its own fixed clock. For each live key it observes the original value and expiry under one guard and translates the expiry to absolute time. The other process recovers that instant through a newly sampled fixed clock at import. The application has a complete key list and exclusive access to the data throughout the transfer. This is a small, offline migration fixture. Applications that can write during migration need a consistent cut and a way to apply subsequent writes. A change of key identity requires a mapping that preserves distinct logical keys. A successful open and a valid CRC alone cannot identify the original Rust types.

`fixture/` contains the actual source and destination checkpoint records, serialized export and expected deadline. Re-running generates a fresh future deadline. The original source directory is separate from the destination. The archived deadline is historical and will naturally expire.

Use Rust 1.100.0 with the locked dependencies available in the Cargo cache. Supply the original and final checkouts and a new work path.

```sh
bash run.sh /path/to/fa058c81 /path/to/adoption /tmp/nazo-migration-run
```

The legacy executable was compiled against the original checkout, and the new executable against the final product tree. Each invocation constructs an independent store using the public APIs. The printed verification result is retained in [run.log](run.log).
