# Independent mathematical and accounting review of Whitney switching

Read `graph/WHITNEY_SWITCH.md` after the root's terminal read-modify-write
correction. No experiment or prior timing matrix was repeated.

The two-cell hint recoding identity is correct for the intended loopless
undirected graph, distinct terminals u,v, and internal set I disjoint from
the terminals. Summing all internal hints cancels each internal raw edge
twice and leaves exactly the terminal boundary. Adding this sum to both
terminal hints implements the switched attachments. Internal hints and raw
identities remain unchanged. Applying the operation twice is the identity,
so the hint rowspace and exact feasibility of all fixed-access queries are
preserved. Parallel edges are compatible with the argument.

The explicit all-target comparison is also correct. Every nontarget direct
term in the selected hard query is retained in equation (3); subtracting one
excludes only its target raw. The eliminated degree-two page has cost
`s OR t`, and a triangle's two internal vertices have minimum cost `2s`.
Enumerating the four remaining core-bit choices confirms the displayed
orientation minima. Before switching, only the two high-degree-side direct
edges can be hard; every other raw has a degree-two endpoint. After switching,
each direct edge has a terminal of degree p+2 and all other raws retain a
degree-two endpoint. Therefore the upper bound covers every declared target,
and the chosen unswitched-side hard edge proves the exact worst bound.

The charged switch uses `|I|+2` hint reads and two hint writes, plus a read and
write of the orientation field. Reading only I would omit the two old terminal
values needed by XOR assignments; the current document correctly fixes this.
The alternative raw-boundary route is conditioned on those raws actually being
readable. An uncharged cached boundary XOR is not assumed.

Three model details should remain explicit:

1. The graph is loopless, terminals are distinct and outside I. A nonzero raw
   delta then affects exactly two hints. Self-loops would not have this property.
2. The R formulas count hint/raw **data-cell probes**. Orientation-field access,
   routing and fixed edge descriptions remain separately charged metadata/work.
3. Each optimality statement compares fixed known before/after encodings. A
   policy selecting orientation from raw values could itself encode information
   in the orientation bit, so it would require a new value-dependent-state model.

No flaw was found in the stated sequential completed-state result. Two hint
writes and the orientation write do not establish atomic concurrent publication.
No performance, native ownership, TTL or crash-durability claim follows.
