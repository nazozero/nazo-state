# Shared lifetime domain measurements

Static, contiguous groups with exactly shared leases; sequential, volatile semantics.
Values remain resident after logical invalidation. These mechanisms are established prior art.

Each number is the median across trials. Read/renew/invalidate times are ns per API operation.
Construction is reported separately in the retained per-trial CSV. Member-write counts are logical work, not CPU stores.

| Records | Groups | Engine | Read ns | Renew ns | Invalidate ns/group | Renewal member writes | Invalidation member writes |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 65,536 | 256 | materialized | 15.84 | 283.29 | 692.96 | 512,000 | 65,536 |
| 65,536 | 256 | shared | 19.20 | 2.23 | 1.61 | 0 | 0 |
| 65,536 | 65,536 | materialized | 15.26 | 24.91 | 5.21 | 2,000 | 65,536 |
| 65,536 | 65,536 | shared | 25.76 | 4.27 | 1.09 | 0 | 0 |
| 65,536 | 65,536 | singleton | 16.44 | 3.59 | 1.32 | 0 | 0 |
| 262,144 | 256 | materialized | 23.15 | 1,623.24 | 2,810.25 | 2,048,000 | 262,144 |
| 262,144 | 256 | shared | 28.60 | 2.39 | 1.75 | 0 | 0 |
| 262,144 | 262,144 | materialized | 25.22 | 36.34 | 5.03 | 2,000 | 262,144 |
| 262,144 | 262,144 | shared | 43.28 | 6.15 | 1.29 | 0 | 0 |
| 262,144 | 262,144 | singleton | 26.07 | 5.34 | 1.57 | 0 | 0 |

The groups=records rows are the independent-lifetime countercase: there is one member per lease, so no member-update multiplicity can be removed.
The shared representation adds a group lookup on a live record read. Neither representation implements concurrent group publication, WAL recovery, member rebinding, or physical collection.
