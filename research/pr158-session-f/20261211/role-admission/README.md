# fix(replication): drain admitted commands before REPLICAOF role changes

Use the existing Pause barrier for direct and EXEC REPLICAOF/SLAVEOF, draining earlier admitted native writes before publishing the role. GET/INFO remain nonexclusive. This does not cover PSYNC FAILOVER or automatic Cluster role changes.

Validation: `{"candidate": {"failed": 0, "passed": 3}, "parent": {"failed": 2, "passed": 1}}`.

Common build provenance and complete tested source patches are in ../common. Focused tests ran separately on a composed O0 libtest; publication trees were not separately fully rebuilt. No performance benefit is claimed.
