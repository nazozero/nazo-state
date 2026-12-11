# C: borrowed RESP3 argv design boundary

Status: source-only follow-up evidence. No implementation, compiler, product test or new performance panel was run. The frozen 3207 → bd9 / ed9 TCP26 experiment remains unchanged.

## Opportunity and ownership

The complete [bd9 codec](https://github.com/nazozero/nazo-state/blob/bd9a93a2b9c418c7b01f10509bed8353014eb69e/crates/nazo-state-server/src/resp_codec.rs) represents Bulk and ordinary scalar payloads by slices borrowed from input. Arrays/maps/attributes own structural containers; Chunked owns a vector of borrowed chunk slices. Thus, after the existing full decode and Frame build validation, a service-specific projection could borrow continuous Bulk arguments and eliminate canonical-wire payload materialization. This is not movement of Frame-owned payloads: ordinary Bulk has no owned payload to transfer.

Empty or single-chunk arguments can also expose a continuous slice. A multiple-chunk argument still needs contiguous materialization under the existing Args get/at contract. Deferring this to command consumers would move or duplicate cost. Public normalize_request must retain its existing wire-returning API.

The current command normalizer accepts only attribute-unwrapped Bulk/Chunked. Integer, Double, Simple and other typed arguments are fully decoded first and then rejected as expected bulk command argument. A borrowed representation must preserve that rejection, not add string conversion.

## Output budgets remain observable semantics

Input Frame acceptance does not prove canonical output fits. A streamed array has seven bytes of outer framing. A fixed array header has decimal_digits(argc) + 3 bytes. MAX_COMMAND_ARGS is 1 << 20, so argc >= 10,000 permits a one-to-three-byte expansion. A near-limit legal input can therefore exceed the existing normalized-output limit.

Removing materialized output requires a counting projection that preserves the original Encoder order: array header, each argument type, bulk/chunk length and item checks, each payload and terminator. Validating every type first and checking the final total later can change which error wins. The full Frame build also supplies validation absent from scanning alone, including Push kind. The earlier direct-token shortcut is not revived.

## Shared interface and cost boundary

A's [coordination comment](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7626924456) preserves from_spans and its borrow lifetime while developing a separate borrowed-argv leaf. It does not yet establish an available mixed borrowed/owned API. Existing from_spans addresses one contiguous base buffer; it cannot express input slices plus separately owned joined-chunk data.

A future C change needs a stable borrowed-argv view and, if mixed ownership is supported, request-level owners without a self-referential movable container or a second copied argv directory. Borrowing must span authorization, routing, execution, effects and wait registration; rx may be consumed/compacted only afterward. Consumed byte count remains the original input length. Consumers that retain work beyond this scope still need valid owned data.

Retaining the entire Frame vector through command execution is not a free solution. Existing layout evidence is Frame 32 bytes versus span 16 bytes on this compiler/platform; an empty canonical bulk's effective framing is six bytes. A wide array of empty Bulk values can therefore retain more structure memory after removing the wire, especially with Vec capacity slack. A mixed carrier or a second argv directory has similar risk. Allocation peak, ready-live ownership, ordinary TCP, chunk-heavy fallbacks and all process costs must be assessed together before any adoption.

This note identifies a possible later dependency on A's borrowed Args work. It supplies no new measured gain, no shared API change and no reason to alter or repeat the ongoing TCP26 study.
