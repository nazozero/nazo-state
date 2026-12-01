# F follow-up: remaining Linux admission errors

F c89ac192 independently accepted fixed-clock/EXISTS/oversized-value behavior and the tested admission range, and identified ETIMEDOUT outside the first classifier. The [Linux accept(2) manual](https://man7.org/linux/man-pages/man2/accept.2.html) also identifies additional protocol/resource errors.

The follow-up adds ETIMEDOUT, ECONNRESET, EPERM, ESOCKTNOSUPPORT and EPROTONOSUPPORT to the existing bounded retry class, and ENOSR to resource backoff. EBADF/EINVAL and invalid listener/epoll state remain fatal. No new retry loop, timer, thread or unbounded buffer was added.

Reproduction (absolute binaries; use allowed CPUs):
```sh
gcc -shared -fPIC -O2 research/75-service/round79/admission79.c -ldl -o /tmp/admission79.so
flock /tmp/nazo-state-round5-timing.lock python3 research/75-service/round79/admission79.py \
 --binary /absolute/nazo-service-research --preload /tmp/admission79.so \
 --core 361 --client 362 --output /tmp/admission79.jsonl
```
The additional controls cover six accept errors, four consecutive ADD failures for each of ENOSPC/ENOMEM (including listener re-registration), MOD/ENOMEM on a slow-reader connection, and fatal accept/EBADF plus ADD/EINVAL controls. The checked output is fixed in evidence/admission-a.jsonl; final ELF digest is in evidence/admission-elf.txt.

F's clock-step finding is retained: if WAL still contains a Put, a key already naturally expired and swept in the old process can reappear after reopen against a rolled-back wall clock. A forward wall step may instead expire a value on reopen. Explicit Delete or a checkpoint omitting the old state removes that recovery basis. This follows the documented monotonic-in-process/new-mapping-on-reopen policy; full Redis wall-clock-step compatibility is not claimed. See [F's actual WAL/checkpoint fixture](https://github.com/nazozero/nazo-state/blob/c89ac19225fbafba8b370a1da82e7f6b6fb63b05/research/42-round79-review/clock_reopen.rs).

Round80 timing rows measure b422cbb9 before this error-classification-only follow-up. Their exact ELF identities remain fixed; they are not silently relabeled as a benchmark of this rebuilt binary.

