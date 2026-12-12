# Sentinel terminal monitor ownership candidate

Base: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`. This independent F leaf is
prepared for validation. Published cfbaced02ff4a468f8b248ec4cd9370838e735b6
failed its first sentinel-only/O0 build with two missing Owner arguments and one
old fixture start signature; zero tests ran. Those compiler errors are corrected
here without changing test targets or assertions. Original logs remain at
`/workspace/scratch/9769885248d9/f-sentinel-results/sentinel-debug-ready`.
Changed Rust files now pass rustfmt1.11.0 from stable1.100.1; product compilation
uses fixed Rust1.100.0. The new revision still awaits actual build/test execution.
No performance experiment has run.

## Cold interfaces and ordering

`Sentinel::request_stop(&self)` permanently closes script admission, requests
child termination, publishes monitor cancellation and unparks the monitor.
`Sentinel::join(&self) -> io::Result<()>` also requests stop, joins the actual
monitor and reaps owned script children. Repeated/concurrent joins share the
completion; a transient child cleanup error retains ownership and permits a
later cleanup attempt. A monitor panic remains an error after cleanup. Joining
the monitor from itself returns `WouldBlock`.

The caller must hold no activity, control, active, history, apply, storage or
Sentinel state lock. The lifecycle mutex is released before thread/process wait.
Queue admission and spawn still use their existing mutex; polling errors keep
the child and its active slot. Poisoned queue cleanup still kills and waits.

Cancellation is checked at Sentinel wire connect/write/read/decode boundaries,
including each PubSub drain iteration. An observed cancellation shuts the link
and returns `Interrupted`. Existing blocking operations retain their existing
timeouts (production monitor I/O uses 20–200 ms). This is not instantaneous
interruption of an already entered syscall or name-resolution operation. There
is no additional Arc or socket registry for wire cancellation.

## Validation still required

The source contains 13 test entries: five lifecycle controls, five script
controls plus one controlled libtest-child entry, and two loopback I/O controls.
The child entry starts no process when run normally. The script controls use
only the same Rust libtest executable; the I/O controls use owned localhost
PING and three ordinary Sentinel HELLO PubSub messages. The wire fixtures use
a one-second I/O timeout to allow controller scheduling; product timeouts are
unchanged. No stress or adversarial traffic is generated.

Compilation, actual test listing, sentinel-only and combined feature regression,
formatting and A's outer-owner integration are pending. Existing incarnation,
peer-identity and timeout fixtures only gain a default owner; the direct
subscription helper additionally passes that owner to the private wire API.
No old successful CI is relabelled as this candidate's validation, and no
runtime/CPU/memory/P99 improvement is claimed.

This leaf does not wire `serve`, admission failure or runtime return paths.
A still owns that composition and the successful-SHUTDOWN versus failed-SAVE
boundary. An externally retained Sentinel Arc still owns its metadata and file
lock; these cold methods retire monitor/thread/transport/script work, not the
external Arc itself. Drop requests stop and reaps scripts but cannot join a
monitor that is releasing the final Arc from its own thread; the explicit
outer-owner join remains required.
