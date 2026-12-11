# fix(sentinel): finish durable promotions when reconfiguration expires

A durably promoted target must survive a later reconfiguration timeout. Complete that decision, retain it after a failed final rewrite, and check the observed election identity before changing current state. Uncommitted elections still abort.

Validation: `{"candidate": {"failed": 0, "passed": 4}, "candidate_only": "Two stale timeout/completion controls passed in the full 146/146 library run", "parent": {"failed": 2, "passed": 2}}`.

Common build provenance and complete tested source patches are in ../common. Focused tests ran separately on a composed O0 libtest; publication trees were not separately fully rebuilt. No performance benefit is claimed.
