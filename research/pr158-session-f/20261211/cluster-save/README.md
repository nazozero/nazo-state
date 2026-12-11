# fix(cluster): fence shared topology after any configuration save failure

Shared transitions mutate live State before configuration I/O. Fence any prepare or publish failure. Private transaction drafts still fail before commit without fencing unchanged live state.

Validation: `{"candidate": {"failed": 0, "passed": 4}, "parent": {"failed": 2, "passed": 2}}`.

Common build provenance and complete tested source patches are in ../common. Focused tests ran separately on a composed O0 libtest; publication trees were not separately fully rebuilt. No performance benefit is claimed.
