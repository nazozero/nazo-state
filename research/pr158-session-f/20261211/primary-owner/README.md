# fix(replication): own downstream registration across worker unwind

Own registration before worker launch and retire it on normal exit, spawn rejection and unwind. Recover a poisoned registry guard for cleanup and drop the removed Peer outside the registry lock. Preserve the 64-peer and full/partial rdb_only behavior.

Validation: `{"candidate": {"failed": 0, "passed": 5}, "parent": {"failed": 1, "passed": 4}}`.

Common build provenance and complete tested source patches are in ../common. Focused tests ran separately on a composed O0 libtest; publication trees were not separately fully rebuilt. No performance benefit is claimed.
