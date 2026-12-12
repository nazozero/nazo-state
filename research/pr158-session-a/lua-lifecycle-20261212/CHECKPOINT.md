# Eager Lua cold owner preparation

Session A; 2026-12-12 08:55 +08:00. Base:
`e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`. Prepared only; no compilation,
oracle execution, performance measurement, publication or acceptance claim.
No c752/80aaf lazy-start or 4b completion candidate is included.

## Prepared contract

- Keep eager install and the one-slot channel. Send Run(Task) or Stop through
  that channel. Accepted work retains the original completion and permit path.
- Cold lifecycle state serializes install, permanent closing and actual handle
  publication. Join takes the handle outside the lock, waits for thread exit,
  publishes the result and wakes concurrent joiners. Repeated joins preserve
  the result, including panic. Self-join fails without discarding responsibility.
- Kill Lua first. Stop/drain every dispatcher before request_stop; command
  admission alone does not fence Lua offload, which precedes admit_command.
  An outer owner can close clients/end reactors, join them, then stop/join Lua.
  The successful shutdown worker only kills/terminals/revokes/finishes; it does
  not send Lua Stop. Failed SAVE must never request this permanent stop.

## Static evidence and costs

- Seven source checks: configured/claim/release unchanged; dispatch changes only
  the message envelope; Task/Finished/Completions and the worker completion/panic
  body unchanged; one-slot FIFO preserved; blocking send/join outside cold lock.
- rustfmt parsed/formatted the three Rust files; git diff --check passed.
  These checks do not establish type correctness or runtime behavior.
- Executor gains a cold Mutex/lifecycle state and Condvar. Channel payload gains
  an enum variant/discriminant and receive pattern; no Task boxing is introduced.
  GET/SET gains no new synchronization, but layout/codegen may change. The idle
  oracle prints actual Executor/Lifecycle/Task/Message sizes when later run;
  no unmeasured zero-cost or performance claim is made.
- Existing panic oracle now performs actual stop/join rather than Arc polling;
  its connection helper becomes visible to the sibling test module. Other
  claim/completion assertions are unchanged.

## Pending validation

- Seven real-owner oracles cover idle source release with retained Waiters/sender,
  closed/duplicate install, source-entry failure, queued wire/completion/permit,
  concurrent join plus self-join, BUSY Lua kill/stop, and rejected late dispatch
  while Stop occupies the slot or after join. None has run here.
- Validate default and Lua cfg builds plus inherited worker/SHUTDOWN oracles.
  Coordinate D's eventual frozen leaf before selecting this implementation.
- Connect the outer lifecycle owner and verify Native first reopen only after
  all actual strong-source workers, including Shutdown, have been drained.
