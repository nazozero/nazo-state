# Shared lifetime domain measurements

Static, contiguous groups with exactly shared leases; sequential, volatile semantics.
Values remain resident after logical invalidation. These mechanisms are established prior art.

Each number is the median across trials. Read/renew/invalidate times are ns per API operation.
Construction is reported separately in the retained per-trial CSV. Member-write counts are logical work, not CPU stores.

| Records | Groups | Engine | Read ns | Renew ns | Invalidate ns/group | Renewal member writes | Invalidation member writes |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 65,536 | 256 | materialized | 32.64 | 291.80 | 784.48 | 512,000 | 65,536 |
| 65,536 | 256 | shared | 42.67 | 2.66 | 1.69 | 0 | 0 |
| 65,536 | 65,536 | materialized | 32.29 | 28.23 | 5.28 | 2,000 | 65,536 |
| 65,536 | 65,536 | shared | 49.41 | 4.40 | 1.19 | 0 | 0 |
| 262,144 | 256 | materialized | 50.25 | 3,619.64 | 2,748.77 | 2,048,000 | 262,144 |
| 262,144 | 256 | shared | 63.01 | 2.41 | 1.79 | 0 | 0 |
| 262,144 | 262,144 | materialized | 64.83 | 62.94 | 6.99 | 2,000 | 262,144 |
| 262,144 | 262,144 | shared | 99.26 | 7.34 | 1.40 | 0 | 0 |

The groups=records rows are the independent-lifetime countercase: there is one member per lease, so no member-update multiplicity can be removed.
The shared representation adds a group lookup on a live record read. Neither representation implements concurrent group publication, WAL recovery, member rebinding, or physical collection.
