# Shared lifetime domain measurements

Static, contiguous groups with exactly shared leases; sequential, volatile semantics.
Values remain resident after logical invalidation. These mechanisms are established prior art.

Each number is the median across trials. Read/renew/invalidate times are ns per API operation.
Construction is reported separately in the retained per-trial CSV. Member-write counts are logical work, not CPU stores.

| Records | Groups | Engine | Read ns | Renew ns | Invalidate ns/group | Renewal member writes | Invalidation member writes |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 65,536 | 256 | materialized | 14.77 | 296.04 | 678.21 | 512,000 | 65,536 |
| 65,536 | 256 | shared | 15.29 | 2.38 | 1.70 | 0 | 0 |
| 65,536 | 65,536 | materialized | 15.72 | 26.25 | 4.95 | 2,000 | 65,536 |
| 65,536 | 65,536 | shared | 22.64 | 4.39 | 1.11 | 0 | 0 |
| 65,536 | 65,536 | singleton | 15.93 | 3.61 | 1.29 | 0 | 0 |
| 262,144 | 256 | materialized | 23.46 | 1,682.63 | 2,653.25 | 2,048,000 | 262,144 |
| 262,144 | 256 | shared | 24.43 | 2.23 | 1.79 | 0 | 0 |
| 262,144 | 262,144 | materialized | 25.38 | 33.57 | 5.04 | 2,000 | 262,144 |
| 262,144 | 262,144 | shared | 38.18 | 6.29 | 1.36 | 0 | 0 |
| 262,144 | 262,144 | singleton | 25.26 | 5.25 | 1.59 | 0 | 0 |

The groups=records rows are the independent-lifetime countercase: there is one member per lease, so no member-update multiplicity can be removed.
The shared representation adds a group lookup on a live record read. Neither representation implements concurrent group publication, WAL recovery, member rebinding, or physical collection.
