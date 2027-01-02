# Data and access contract

A collection identifies records by an exact sequence of key bytes. Each live key has one value, also a byte sequence, and either a precise deadline or permanent lifetime. Empty keys and empty values are valid. A lookup distinguishes absence from a present empty value. Multiple codecs may agree on the same byte sequence. Primitive integer codecs use fixed-width little-endian bytes. The optional wire type `DecimalI64` encodes signed 64-bit counters in canonical ASCII decimal, so typed Rust updates and RESP counter commands can share the same values. Its decoded view is an `i64`. Leading zeros, a leading plus sign and negative zero are rejected. String codecs use UTF-8. Applications define canonical keys, field encodings, schema evolution and any version bytes needed by their data. No Rust address, destructor, hash implementation, native structure padding or pointer width forms part of this contract.

A raw reader receives the exact value as a contiguous borrowed slice for the callback's duration. The caller can copy it to extend its lifetime. An owned return may transfer a suitable resident allocation. An implementation must account for materialization when its physical representation cannot directly satisfy a contiguous read or transfer. API calls that just check membership, modify a deadline or delete a value do not require interpreting an application payload.

A typed handle attaches key and value codecs to this data. A named Rust collection records its initially declared codec pair as a process-local guard against accidental reinterpretation. The explicit raw handle and codec views operate on the same bytes, and the Rust type identity is never written into a row or WAL frame. Its key encoder derives exactly the key used by raw access. Its value decoder may validate and lend a view of a record, or construct an owned object. The caller can read a selected field through a projection that validates only the bytes it inspects. Validation of the whole record remains available through the value codec. In a multi-key snapshot, `snapshot.get(i)` runs the full decoder for position `i`. Use `snapshot.project(i, projector)` to inspect only selected wire bytes under the same guards. The projector can return a borrowed slice. Missing and expired positions return `Ok(None)` without invoking it. Duplicate keys keep their positions in input order. A read borrows under the shard guards; returning references that outlive them is disallowed by the Rust API.

A fixed-width field update takes a typed key, a byte offset, and a fallible callback over exactly that many mutable bytes. For example, `update_field::<8>(&key, 12, edit)` addresses bytes 12 through 19 of the application's wire layout. A missing or expired key returns `Ok(false)` without calling the callback. A live value too short for that field returns an error. Readers observe the complete old or new value. A callback error or unwind restores the original field. A successful edit preserves the allocation, other bytes and the precise deadline. The callback runs under the shard write guard. Its application is responsible for preserving any invariants involving other fields. Write and Sync record the changed field when replay can establish the preceding value and deadline. Other cases use a full post-image. Both use the store's usual acknowledgement and recovery rules, including ambiguous I/O failures. [Public examples and regression tests](../../crates/nazo-state/tests/typed_access.rs)

A transaction observes all declared keys at one point, validates staged changes and publishes atomically. Deadline and durability rules apply identically to the raw and typed interfaces. The service observes the same byte content and reliable publication boundaries. The journal records logical byte operations, so rearranging an in-memory row within a deployment does not require a new application encoding. Recovery must reject complete corrupt frames and handle incomplete tails under the documented durability protocol. [Reliability contracts](../operations/reliability.md)

## Vector images and recovery

The first native vector read can promote a copied vector image to a resident
index. Each newly built index gets its own `VINFO` UID, including after
recovery. Promotion preserves the serial stored in the image. Replaying
member operations updates that counter. A chunked vector checkpoint stores
the logical members, embeddings and attributes and starts the restored
counter at zero before replaying later operations. Applications should use
their own persistent identifiers and revision numbers if they need stability
across rebuilds. Two images with the same logical members can differ in these
metadata fields.

Deadline renewals for byte strings record their physical length, including
values that start with `FF 76`. Recovery rejects a length mismatch. A staged
vector renewal uses zero because it describes a logical collection. If the
predecessor is a copied byte image, replay must decode it as a vector before
accepting that marker. Native vector replay requires the `vector` feature.

During development, a WAL written with the former prefix-based length rule
may fail to open. Export affected data with the writer that created it before
switching versions.

## Freedom of physical representation

An implementation may store a record together, split fields, use one or several physical banks, or group keys with common bytes. Selection is internal. Applications need no engine selector, physical width parameter or row-layout declaration. A field hint could assist an implementation, provided that unavailable, incorrect or inapplicable hints cannot change the logical results of raw reads, TTLs, ownership returns or durable replay.

Representation choices have measurable consequences. Storing an early field next to an index can save a pointer chase. It can also force reconstruction of contiguous bytes, increase every index slot, or make growth and ownership transfer more expensive. A shared key prefix can reduce storage while concentrating writers on one guard. Comparisons must include those operations, the transition into and out of a shape, and the fallback path for unrelated records. [Physical alternatives and results](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/README.md)

A persistent byte store can validate and remove a value in one operation with
`store.try_take(key, |bytes| validate(bytes))`. The validator returns
`io::Result<()>` under the shard write lock. A missing or expired key returns
`Ok(None)` without calling the validator. A live value is returned as an owned
`Vec<u8>` after the delete record reaches the store's Write or Sync boundary.
A heap-backed value can transfer its allocation to the caller.
