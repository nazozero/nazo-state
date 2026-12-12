# EVALSHA: reuse the canonical digest already owned by lookup

Base: 3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a. The actual script.rs bytes were compared with c776 and are identical. This independent candidate does not include Source-failure, lazy worker, resource Arc, callback-cell or completion-event changes. Current evidence is source inspection and rustfmt exit0 only: no Cargo, actual tests, normal ELF or performance executions.

## Existing repeated work

Scripts::lookup converts the request digest to an owned lowercase String, holds the existing cache mutex to promote its LRU entry and clone its immutable source Arc, then discards that already-canonical String. After creating a fresh VM and compiling the cached source, Prepared::new computes SHA1 over the complete source again and allocates a new name String. The latter name is used for Running/error attribution. EVALSHA does not need a second full-source hash if lookup returns the owned key associated with the immutable source snapshot.

The production change is confined to script.rs. Private lookup returns its source Arc together with that existing String. Prepared retains the name and uses it after successful compilation. Plain EVAL continues to compute the complete-source digest after successful compilation and publishes through the original remember path. Every VM/config/RNG/native callback/bootstrap/compile/invoke/kill path remains the original path. SCRIPT LOAD still validates by compiling, and no compiled artifact is cached.

A miss explicitly drops the cache guard before its temporary hash String is destroyed. A terse Option::map inside the guard's scope would otherwise move that deallocation under the mutex, extending the miss critical section. The explicit drop preserves the original unlock-before-destruction boundary.

## Closed ownership invariant

Cache, its source map, and Scripts.cache are private within the script implementation. No public method returns a mutable Cache/map/source reference or its lock guard. The only production map insertion is remember, whose two call sites are:

- SCRIPT LOAD computes digest(source) from the complete input, then calls remember(hash, source, true) only after successful validation.
- successful plain EVAL computes digest(code) from the complete input, then calls remember(name, code, false).

The only other map mutations are LRU eviction (removing the existing key) and SCRIPT FLUSH (replacing the whole Cache with Default). lookup can promote LRU order, clone an immutable source Arc, and own the request's lowercase key; it cannot rewrite source bytes. SCRIPT EXISTS reads exact keys and retains its existing case-sensitive rule. The source text and name returned by one lookup therefore satisfy name == lowercase SHA1(full source). Equal SHA1 values for different source texts do not break that invariant: remember retains the existing first source under that same digest, and both source digests are the same.

The cloned Arc holds immutable bytes while the VM is compiled. A concurrent flush can remove the cache owner, but it cannot mutate the retained bytes/name or make this candidate republish an EVALSHA entry. The private Prepared keeps the name through execution and diagnostics; it exposes no public mutable service-cache alias. Function catalog loading/recovery is separate and never writes this transient source map.

This is a different ownership boundary from the rejected Lua register_c_function length cache: GlobalState's publicly mutable c_functions Vec and global_mut permit same-length replacement. That refutation remains valid and is not changed by this proposal. Here no new validity cache, length inference or public mutation restriction is introduced.

## Common semantic oracles

Both arms include exactly the same digest_tests.rs bytes and the same cfg(test) module declaration. The original script.rs test prefix remains byte-identical.

1. full_source_hash_and_case_insensitive_evalsha_keep_the_canonical_name: an independently frozen complete-source SHA includes the shebang and comment. Lowercase, uppercase and mixed-case EVALSHA/EVALSHA_RO prepare the same canonical name and readonly flags. SCRIPT EXISTS preserves its separate exact-key behavior, and cached bytes equal the complete input.
2. misses_and_invalid_loads_do_not_publish_or_rekey_cached_source: missing, malformed-length and invalid-UTF8 digest requests retain exact NOSCRIPT replies and leave the seeded cache unchanged. Invalid source/header loads must fail without inserting a source under their digest.
3. promotion_pinning_eviction_and_flush_preserve_source_digest_pairs: 500 valid EVAL cache entries establish the existing cap without constructing 500 unrelated VMs. Actual Prepared::new lookup and SCRIPT LOAD transitions then prove promotion, eviction order, pin survival and complete flush. Every retained key is rechecked against its full source digest; LRU entries are unique and present in the source map.
4. prepared_sha_name_survives_flush_and_matches_eval_error_bytes: a program prepared by uppercase SHA survives a subsequent flush, retains its canonical diagnostic name, does not resurrect the cache, and returns the exact same error bytes as plain EVAL of the same source.

The tests exercise functional identity, cache policy and lifetime boundaries. They do not count digest calls or use a candidate-specific test path. The LRU fixture uses the private remember insertion contract for its 500-entry setup; it does not claim to be a TCP/Lua compile benchmark. Actual compilation and tests remain pending.

## Cost accounting and next validation

The intended removed work per successful EVALSHA is one SHA1 scan of the complete cached source and its replacement name allocation. The original request-normalization String lives through compilation instead of being freed immediately after lookup. That extends the lifetime of roughly one canonical name buffer; the private return value now contains an Arc plus String, which can change return ABI/stack pressure or inlining. These are real candidate costs, not measured improvements. No Cache/Scripts fields, per-entry objects, extra maps, synchronization objects or locks are added. Other command routing and Lua module initialization are unchanged.

First run all four exact common tests on parent and candidate with independently fresh full-default lib-test ELFs, fixed source trees/manifests/lock and actual rustc feature/profile evidence. Then use the original normal full O3 service plus five original drivers and original Lua panel. Account for constructor, through-first-use and warm cost, ordinary TCP/embedded controls, real A/A, qualification failures and adverse cells. The expected complexity reduction is not an adoption criterion without those results.

## Immutable compiled artifacts: separate research boundary

Current EVALSHA creates a fresh VM and compiles source on each request. Function and LuaProto cannot be shared across those VMs: Function is provenance-bound to a Lua owner; Proto contains GC-owned constants/children/strings and mutable closure cache state. Existing try_dump_lua51 can export complete-debug immutable bytes without retaining Lua/GC handles, so a same-build in-process binary artifact is a plausible independent boundary. Fresh VM/globals/RNG/config/observer/thread ownership and the original invocation/kill path would still be required.

That mechanism is not ready for a small user-source cache change. The current Bootstrap cache explicitly limits its proof to one fixed internal program. General undump still has an ordinary vec! string temporary outside its budgeted Buffer alias. Optional export, retained artifact capacity, input-buffer copies, temporary undump allocation, cache eviction/flush/pinning, and failed/retried loads need a complete accounting proof. A cache must attach only to the existing entry snapshot so an old in-flight initializer cannot resurrect a flushed entry. Dumped bytes are interpreter-build local and must not replace native persistence formats. No compiled cache has been added here; the canonical-name candidate can be validated independently while that larger boundary remains open.
