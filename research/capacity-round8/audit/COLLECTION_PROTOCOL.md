# Q8 collection protocol deviation and recovery

This note records an operational interruption. It does not relabel the original
campaign as uninterrupted or certify that every physical attempt was archived.
The measured source, both ELF files, plan, workload, order, seeds, timeout and
statistical definitions remain unchanged.

## Original collection and failed clean-stop assumption

The original `/tmp/nazo-q8-campaign-c1` began at
`2026-11-29T16:57:40.168927+00:00`. It archived jobs001–181 successfully, including
362 stdout/stderr gzip members. The next job182 then waited for more than
30 minutes in the original nonblocking, one-second flock polling loop. Other
cooperating studies used blocking waits or held a lock for a complete suite.
The intended operational change was blocking acquisition before each process.

A coordination-only process acquired the same lock at Unix1795973730.834029
and automatically released it at1795973760.9689279. It executed no benchmark.
The acquired-guard response was directly followed by one Ctrl-C tool call to
the original coordinator session. The tool returned exit130 in0.029361852s;
the Python waiting-handler did not write its planned final state. A later
tool probe returned `Unknown process id`. The original manifest consequently
still says `running`, contains181 successful records, and has no final
`source_after` or normal interruption reason. Those bytes are preserved.

The exact UTC of the Ctrl-C was not separately captured, and the next explicit
state check occurred after the guard's automatic release. The intended locked
interruption is therefore not promoted into an exact timestamp proof.
**A prior unarchived attempt of job182 cannot be excluded.** Jobs183 onward
could not have started: the frozen runner writes a job's raw records before
advancing, and no182-or-later raw file exists. All362 retained members have
matching compressed/decompressed hashes and lengths. None of those181
observations is selected for replay.

## Explicit recovery contract fixed before new results

A new continuation directory copies the original manifest, plan and schedule
byte for byte and preserves the original362 gzip members with their hashes.
Its new controller uses the original runner's identity checks, subprocess
execution, validation, raw writer and summarizer. It waits using blocking
flock and records that control protocol separately. The unchanged independent
numeric verifier is not weakened to accommodate a missing archived record.

- Jobs001–181 are inherited evidence, never rerun.
- Job182 is one explicitly identified recovery observation; a prior unarchived
  attempt is possible and has no usable result. No favorable value was available
  to select or discard.
- Jobs183–342 run in their original order for the first time.
- The target is342 valid archived observations, with physical attempts in
  `{342,343}`. A successful final arithmetic audit covers the archived matrix;
  it is not certification of a pristine original collection.
- All primary raw and summaries retain jobs181/182. A separate sensitivity
  analysis excludes their **whole paired round**, comparing the remaining four
  native-inline4096/s16 shrink-versus-retain pairs. This rule was fixed before
  inspecting continuation results, so this recovery pair cannot alone justify
  an adoption claim.

## Identity, process observations and budget

[CONTROLLER_TERMINATION.json](CONTROLLER_TERMINATION.json) records the raw-prefix
audit, tool result, guard times and unchanged source/ELF. Original session
closure and successful write-opens of the two unchanged ELF inodes support the
post-stop no-owned-execution check. Neither file was written, truncated or
replaced; SHA, dev/inode, size and mtime are identical before and after.

That check has a precise limit: Linux normally rejects a write-open to a live
executable image with [ETXTBSY](https://man7.org/linux/man-pages/man2/open.2.html),
but the kernel has an exception for
[pre-content watched executables](https://kernel.googlesource.com/pub/scm/linux/kernel/git/jack/linux-fs/+/0357ef03c94ef835bd44a0658b8edb672a9dbf51).
Successful opens are observations about the two exact inodes under ordinary
executable write exclusion, not a global process scan or a proof about every
possible mapping. This limitation does not remove the job182 uncertainty.

The last original waiting telemetry had67.1505859979734s of known active
controller time. The unknown interruption/queue tail is not filled in as zero
or invented as normal final timing. For the900s budget, the entire428.88458824157715s
wall interval from guard release to the recorded post-stop check is withheld
as a conservative **budget reserve**, including idle/review time. It is not an
observed benchmark duration. This leaves about403.964826s for continuation
active time; new lock waiting remains separately recorded. Scientific phase
wall/CPU values come only from completed measured processes.

The original frozen `run.py` and PLAN are unchanged. This additional controller
is a disclosed recovery instrument, separately hashed and independently
reviewed. No source speed-up, memory benefit or adoption conclusion follows
from fixing the queue protocol.


## Final closure: the reviewed continuation also stopped

The preceding recovery contract is historical. Its conditional342-observation
target was not reached. The second tool interruption left253 archived
observations and89 pending records, without a normal controller final receipt.
The reviewed rule that a continuation cannot itself be continued now applies;
no further recovery or replay is authorized by this protocol.

The final status is190/190 throughput,63/114 latency and0/38 formal census.
Current physical attempts are253–254, not342–343. The unchanged full verifier
rejects this matrix. The separate partial verifier and portable package audit
validate retained evidence and completed throughput only; neither converts
the plan into a completed campaign. Both historical manifests, raw streams,
controller and receipts remain unchanged. See
[SECOND_INTERRUPTION_REVIEW.md](SECOND_INTERRUPTION_REVIEW.md),
[INCOMPLETE_FULL_GATE.json](INCOMPLETE_FULL_GATE.json), and
[PACKAGE_AUDIT.json](PACKAGE_AUDIT.json).
