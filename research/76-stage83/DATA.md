# Dataset boundaries

| Files | Use |
|---|---|
| seven-metrics.csv | Each arm and each pass separately. Units are operations/s, CPU/ns per counted operation, KiB, ns. Available count and min/max accompany the median. |
| paired-metrics.csv | Candidate divided by each comparator at the same repeat number. Favorable count and the raw list of ratios are retained. |
| history-breaches.csv | Automatic selection of qualified groups that cross the historical comparison review threshold. Server/client CPU scopes appear separately. Aggregate and role-specific tails can flag the same observation. |
| native/ | Official frozen harness with compact retained rows, plus separate public interface and one-shard controls. |
| memory/ | RESP2 closed-loop and bounded FIFO supplements. RSS/PSS refers to simultaneous sampled total, unless server or client is explicit. |
| sync/ | Historical read panels and the successful-write/AOF comparison. All plans, actual response/op records, identity and clean-reopen checks. |
| dyn/ | Supplemental API-native public dynamic read vs all-Keep transaction. |
| offered/ | Separate 15k scheduled diagnostic, no complete-work qualified pairs. |

To rebuild the cross-table projections and file checksums from the retained rows:

~~~sh
cd research/76-stage83
python3 sync/verify83.py
python3 combine83.py .
~~~

Retained diagnostic rows, plans and projected resource records are compact. Full raw attempt windows and histograms remain on their original container paths. Sample counts are never pooled. Throughput, RSS/PSS and latency of different passes remain distinct. The threshold flag notes an engineering comparison, with release and semantic scope settled by the per-panel contract.
