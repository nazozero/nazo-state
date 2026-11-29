# Startup readiness correction

The first source-bound final qualification passed 48 memory cases and four
Nazo/Kevy durable cases, then stopped at case 53 (Redis durable write). Redis
accepted a TCP connection during clean-reopen AOF replay and returned
`LOADING Redis is loading the dataset in memory` to the initial PING. The
harness incorrectly treated that expected startup state as a final startup
failure. The complete 53-case record remains in
`qualification-loading-failure.json.gz`, including its old source and ELF
hashes; no completed result or failure is replaced. These are correctness
qualification cases, not performance observations.

The adapter now waits only for connection establishment or an explicit LOADING
startup response, with its existing startup deadline. Other PING errors fail.
No measured operation is retried, no sync mode is relaxed, and no data is
reinitialized on reopen. The corrected source receives a new build receipt and
a new complete qualification record.
