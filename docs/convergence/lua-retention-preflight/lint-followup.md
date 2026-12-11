# Idle roster parser lint follow-up

The exact research source f6773795, run48798468749, correctness job150029801520
failed in strict Clippy at retention.rs:16: chunks_exact_to_as_chunks. The
complete original log remains here (129502 bytes, SHA256
9d2418394761d783c75fb335a6bea5791aff8734eee501ee9629e8300f7b8926).
The subsequent product tests in that job were skipped. Its separate default
ThinLTO release job150029801033 succeeded; that is a distinct scope.

This change expresses the already-checked even-length pair iteration as
as_chunks::<2>().0. It does not relax lint or change the protocol, products,
measurements, hot loops or existing raw values. The frozen first performance
run48798468926 continues on f6773795 and is not retried for this test-tool fix.
This validation branch does not match the performance workflow push trigger.
Any new CI result validates its exact tool source, not a remeasurement of the
old frozen driver or a new production delta.
