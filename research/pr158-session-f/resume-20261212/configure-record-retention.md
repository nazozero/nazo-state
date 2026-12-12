# F configure-record retention: common controls and product leaf

- Base: 06826451ecb948aea0bcb07d46102777c94af63d.
- Common: f747688ba4aa5a40006285471098b2e75925a805.
- Branch: research/pr158-session-f-configure-record-20261212.
- Common oracle SHA-256: d7d3f3f1070d9cee76cf56c7ce53edc418dbebc2f4a8f7ad50a4ba24cf537117.
- Status: static preparation only; no compile, test, experiment or push.
- This leaf does not change the four prior terminal-wake controls or receiver registry HOLD.

## Exactly two common controls

Prefix: replication::follower::configure_record_tests::

1. configure_notification_poison_retains_record_for_terminal_wake
2. configure_slots_poison_retains_record_for_terminal_wake

Both begin with unpoisoned apply/state and poison only notification bookkeeping.
A real normal configure(None) must panic and thereby poison apply/state.
The same live Session/Record and original transport clones survive all assertions.
A worker uses production Delivery::wait_in_process(None) and the real wake_pair;
no upstream TCP timeout substitutes for its independent notification progress.

The notification case must return normally from that wait. The slots case must
wake, then retain the ordinary take_ready poison panic; that panic is captured,
and the worker is actually joined. This is exit evidence, not restored business
operation. Record identity, role/cursor metadata, TCP EOF and poison bits are
checked. Normal configure/wake remain poisoned afterward.

Before any rescue notification, freeze wait completion, EOF, closed and metadata.
Only then explicitly wake and native-join the worker, including on the expected
common failure. RAII closes an unstarted gate or wakes a started worker before
join; a 20-second child-process guard bounds even unexpected cleanup failures.
The 2-second channel/socket guards are failure bounds, never performance claims.

Expected common negative marker:
CONFIGURE_RECORD_RETENTION_ORACLE negative=record_lost_before_terminal_wake

The marker assertion occurs only after ordinary poison, metadata, EOF and actual
cleanup join checks. Each outer exact test launches only itself in a bounded
child; the outer stdout contains its own libtest summary, while the child log
and child receipt are emitted to stderr. Passing arms require the completed
marker. Preserve this source distinction when auditing test counts.

## Minimal product delta

The product changes only State.client.take() to State.client.as_ref() at normal
configure wake. The existing State.client=None runs only after wake succeeds.
There is no extra Arc clone, business poison recovery or poison clearing.
Terminal revoke can then find the same Record after ordinary wake panics.
Root owns publication and isolated paired acceptance. A owns final integration.
