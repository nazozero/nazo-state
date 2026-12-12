# Typed lifecycle stock R2 and frozen ELF handoff

Status: corrected successor prepared; product performance remains HOLD.

The first helper45dbb519 / run48978302585 remains failed with zero timing
windows. Its baseline c721 default server/Native/Commands compiled, but the
helper incorrectly treated target and host serde_json as unique by name when
linking the D driver. R4 was never compiled. Artifact16619331895 retains the
original evidence; it does not contain the baseline ELF or rlib bytes. This
successor must reconstruct those unavailable bytes and does not call the old
failure a successful or reusable build.

## Fixed source and measurement scope

P c7218b734c300c207c6f69959338aad2eb4e9fb3 / tree080fec200f737e4b37a514b3742de488670668e4.
N R4 53d5476e0b152e5581ef0699f5bdbab9110ea0a7 / tree079a200217ee08091da616d044044ceed0988419.
No Counter, Native, C or H candidate is included. R4 sourceCI48973611126
passed16 jobs with2 original branch skips; fresh O0/debug2 default411,
withoutSearch396 and withoutReplication210 are correctness evidence only.

One fresh source and target per arm; Rust1.100.0 actual checked-in default
release O3/CGU1/ThinLTO/debug1. The original framework, sampling, drivers,
owner and owner_signals remain byte-identical. Runtime extern selection now
follows the actual server-lib rustc --extern rmeta/rlib path to the exact
Cargo artifact. Host libraries are not selected by an opt-level heuristic.

On ordinary build completion or failure, actual target-contained Cargo link
inputs are retained with hashes under builds/ROLE/rlibs. Each completed arm
also retains server, Native, Commands, the unchanged seven-source D driver,
and two optimized cache oracle ELFs. One shared wire brings the complete
payload to13 unique ELFs. The full output root is the payload: no duplicate
ELF copies are added. The upload runs even after failure; partial artifacts
have no successful receipt and cannot enter measurement. A target is removed
only after all its extra inputs, cache controls and retained bytes are checked.

Four cache source files are exact old P f7ca6758 and N c75287c8 inputs. The
three thin wrappers preserve the old assertion/model bodies and only remove
Cargo-specific server discovery. Each arm links Embedded and TCP test
harnesses using its real release libraries with O3/ThinLTO/CGU1/debug1, lists
the unique original exact test, then runs it under the owned command group.
Each has an isolated TMPDIR; TCP points to that arm's frozen server. The
original500-entry cache boundary, pinning, eviction, errors, isolation,
FUNCTION and reopen controls remain. See cache-oracles/provenance.json.
These are correctness executions, not timing windows or demand measurements.

## Review and followup

Build success does not approve performance. Root must review actual profile,
freshness, source anchors, cache results and frozen bytes, then commit
research/pr158-session-a/typed-lifecycle-stock-r2-20261212/REVIEW.json outside
the immutable helper. Receipt v2 binds all controller inputs. Measurement
consumes that fixed artifact once; it installs no Rust and has no build fallback.

The ordinary inventory is unchanged:15 Memory cases,4AA plus4AB pairs, at
most240 windows. All AA precede eligible AB; original d8df thresholds,
invalid windows, adverse results and tail-coverage rules remain. D execution
stays disabled. The12-case D proposal now names R4 and still requires its own
reviewed identity/subset envelope. The old54-case study is neither rerun nor
relabeled. Independent results do not establish composition acceptance.

Both build and measurement hold an exclusive resource lock; this shared local
host requires inode265119. Pending-only cancellation, waitable leader/group
identity and scoped descendant reaping remain unchanged. The measured host's
actual affinity, physical groups and cgroup quota are checked separately from
the build host. Partial, failed or client-limited evidence cannot become an
acceptance claim through CI exit status.
