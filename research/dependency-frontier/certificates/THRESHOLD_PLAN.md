# Frozen hypothesis: index-free generated threshold algebra

Saved before new bounded checking, 2026-11-29. This refines the accepted
Prefix/FrozenCuts model and does not overwrite its evidence.

Represent every certificate by two exclusive numeric thresholds. Prefix(k)
becomes (k+1,k+1); an ordinary pair may have noncanonical thresholds in empty
color gaps. Parent joins and certified joins/meets are coordinatewise max/min.
The algorithm stores principal stamps, the finalized boundary, and the latest
finalized event level in each of two implicit colors; it stores no color rows
or expression nodes. New universal events get (n+1,n+1); a nonuniversal event
gets its parentwise maximum with its new implicit color coordinate set to n+1.

Hypothesis: for every certificate generated from principal stamps and empty by
join/meet, event x belongs iff its retained principal stamp is componentwise
<= the certificate. Raw arbitrary externally supplied threshold pairs are NOT
covered; a known attack is a=(1,1), b=(0,2), supplied (1,0), which denotes {a}
in the raw-color model but fails a-stamp comparison. Also semantic inclusion
between arbitrary generated certificates may not equal componentwise order:
meet(a,b)=(0,1) and (0,0) both denote empty.

Independent acceptance: enumerate all naturally labelled width-two posets
through n=8 with explicit transitive-closure/ideal oracle. For every state
compute the complete finite closure of principal stamps+empty under max/min,
check all operation pairs, exact all-ideal coverage, all old certificate
meanings, event-stamp reachability, implicit-color invariants, and width-three
rejection. No engine/hardware benchmark. Each run budget <=60s; if exceeded,
preserve partial results and narrow before any further search.

The possible connection to Felsner online forward realizers / existing online
dimension-two algorithms is being independently reviewed. Mathematical success
here will not be asserted as worldwide novelty without that review.
