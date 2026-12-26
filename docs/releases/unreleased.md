### Breaking change — Vector Sets

Vector Sets now use native DiskANN storage with member-level WAL records and chunked checkpoints. Upgrades from earlier Vector Set storage formats and downgrades to older servers are unsupported. Export the original vectors, member names, attributes and collection settings before upgrading. Recreate the sets in a fresh data directory and keep the old directory intact for rollback.

The optional `.nzgr` file contains only derived graph data. Keep the authoritative checkpoint and WAL together when backing up a database.
