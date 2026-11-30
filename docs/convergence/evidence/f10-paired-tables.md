# F10 measured results

All repeats are retained. TP and sampled tails are different passes. Ratio = named numerator/denominator; TP higher and CPU/tail lower are favourable. Each reported paired ratio is the median of the per-repeat ratios, not the ratio of the two absolute medians. These are exploratory guest measurements, not physical isolation or fixed-arrival SLO certification.

## Absolute complete-path medians

P99.9 is calculated only for runs with at least 100,000 samples. Parentheses give qualified repetitions / all planned repetitions. A median with fewer than 5/5 is conditional on the qualified subset, not evidence that all five runs meet a tail target.

| Work | Engine | TP Mops/s | CPU ns/op | sampled P95 ns | sampled P99 ns | sampled P99.9 ns (qualified) |
|---|---|---:|---:|---:|---:|---:|
| read | nazo | 16.4452 | 241.6770 | 501.0000 | 621.0000 | 1673.0000 (5/5) |
| read | f8_exact_vec | 30.6535 | 130.0103 | 461.0000 | 591.0000 | 882.0000 (5/5) |
| read | kevy | 24.1388 | 165.6721 | 350.0000 | 470.0000 | 842.0000 (5/5) |
| read | kevy_high | 30.3796 | 131.2092 | 320.0000 | 421.0000 | 631.0000 (5/5) |
| changing_write | nazo | 10.3734 | 374.2359 | 581.0000 | 701.0000 | 2665.0000 (5/5) |
| changing_write | f8_exact_vec | 12.2999 | 315.7773 | 521.0000 | 641.0000 | 2445.0000 (5/5) |
| changing_write | kevy | 7.2312 | 527.2643 | 811.0000 | 1011.0000 | 15103.0000 (5/5) |
| changing_write | kevy_high | 9.3747 | 407.5979 | 661.0000 | 822.0000 | 10671.0000 (5/5) |
| mixed20 | nazo | 11.9409 | 326.4771 | 581.0000 | 711.0000 | 2655.0000 (5/5) |
| mixed20 | f8_exact_vec | 21.2463 | 177.3186 | 531.0000 | 641.0000 | 2133.0000 (5/5) |
| mixed20 | kevy | 14.3930 | 269.7522 | 721.0000 | 902.0000 | 1673.0000 (5/5) |
| mixed20 | kevy_high | 15.6694 | 246.5456 | 731.0000 | 872.0000 | 2635.0000 (5/5) |
| mixed50 | nazo | 10.6232 | 369.3059 | 621.0000 | 761.0000 | 3225.0000 (5/5) |
| mixed50 | f8_exact_vec | 14.1146 | 272.4820 | 561.0000 | 671.0000 | 2745.0000 (5/5) |
| mixed50 | kevy | 10.9720 | 347.5329 | 811.0000 | 1002.0000 | 12583.0000 (5/5) |
| mixed50 | kevy_high | 10.6243 | 355.3880 | 731.0000 | 882.0000 | 2835.0000 (5/5) |
| tx2 | nazo | 11.8653 | 317.4509 | 561.0000 | 811.0000 | 13511.0000 (5/5) |
| tx2 | f8_exact_vec | 12.0569 | 313.2320 | 551.0000 | 792.0000 | 15047.0000 (5/5) |
| tx2 | kevy | 0.1601 | 8021.3330 | 58239.0000 | 102463.0000 | — (0/5) |
| tx2 | kevy_high | 0.1782 | 7251.8347 | 56575.0000 | 99263.0000 | — (0/5) |

## Mixed workloads by role

These are the read/write subdistributions from the sampled pass. CPU/op remains the whole-process metric; it is not allocated to roles. Samples show the minimum–maximum across repetitions.

| Work | Engine | Role | Samples min–max | P95 ns | P99 ns | P99.9 ns (qualified) |
|---|---|---|---:|---:|---:|---:|
| mixed20 | nazo | read | 2,219,698–2,447,107 | 551.0000 | 651.0000 | 2443.0000 (5/5) |
| mixed20 | nazo | write | 554,530–612,165 | 661.0000 | 821.0000 | 3817.0000 (5/5) |
| mixed20 | f8_exact_vec | read | 3,298,596–3,843,932 | 511.0000 | 621.0000 | 1822.0000 (5/5) |
| mixed20 | f8_exact_vec | write | 824,320–960,896 | 581.0000 | 701.0000 | 2755.0000 (5/5) |
| mixed20 | kevy | read | 2,538,194–3,172,244 | 470.0000 | 611.0000 | 1122.0000 (5/5) |
| mixed20 | kevy | write | 634,590–794,144 | 891.0000 | 1062.0000 | 16495.0000 (5/5) |
| mixed20 | kevy_high | read | 2,683,091–2,891,561 | 421.0000 | 541.0000 | 2013.0000 (5/5) |
| mixed20 | kevy_high | write | 670,741–722,983 | 861.0000 | 1002.0000 | 16311.0000 (5/5) |
| mixed50 | nazo | read | 1,193,706–1,343,709 | 591.0000 | 701.0000 | 2765.0000 (5/5) |
| mixed50 | nazo | write | 1,193,682–1,343,063 | 641.0000 | 802.0000 | 12631.0000 (5/5) |
| mixed50 | f8_exact_vec | read | 1,589,996–1,805,111 | 551.0000 | 651.0000 | 2555.0000 (5/5) |
| mixed50 | f8_exact_vec | write | 1,589,028–1,803,285 | 571.0000 | 691.0000 | 2935.0000 (5/5) |
| mixed50 | kevy | read | 1,098,296–1,316,646 | 531.0000 | 701.0000 | 2555.0000 (5/5) |
| mixed50 | kevy | write | 1,095,468–1,317,130 | 882.0000 | 1081.0000 | 16623.0000 (5/5) |
| mixed50 | kevy_high | read | 1,222,368–1,668,822 | 451.0000 | 561.0000 | 2053.0000 (5/5) |
| mixed50 | kevy_high | write | 1,223,476–1,670,986 | 791.0000 | 941.0000 | 13247.0000 (5/5) |

## Sampling-density comparison: each pass has its own throughput

The table uses the throughput actually completed in each pass; it never attaches a throughput-pass rate to a sampled/full latency distribution. `+` means ExactVec had higher throughput in that paired repetition, `−` lower, `=` equal. All five signs and ratios are retained. Full-pass cases were collected in a later cohort; the fixed engine order is not a fully position-balanced Latin square. These differences do not isolate clock/HDR cost alone.

| Work | Pass | Comparison | ExactVec Mops/s | Control Mops/s | Median paired TP ratio | TP ratios per repeat | TP signs |
|---|---|---|---:|---:|---:|---|---|
| read | throughput | ExactVec/kevy | 30.6535 | 24.1388 | 1.2388 | 1.2849 / 1.2176 / 1.1867 / 1.4069 / 1.2388 | + / + / + / + / + |
| read | throughput | ExactVec/kevy_high | 30.6535 | 30.3796 | 0.9675 | 1.0911 / 0.9675 / 0.9006 / 0.9372 / 1.1100 | + / − / − / − / + |
| read | sampled | ExactVec/kevy | 25.9823 | 23.5752 | 1.1051 | 0.9656 / 1.1278 / 1.1051 / 1.1018 / 1.3249 | − / + / + / + / + |
| read | sampled | ExactVec/kevy_high | 25.9823 | 28.5937 | 0.9032 | 0.7767 / 0.9946 / 0.9032 / 0.8457 / 1.1295 | − / − / − / − / + |
| read | latency | ExactVec/kevy | 11.8133 | 14.1021 | 0.8377 | 0.8508 / 0.7860 / 0.7149 / 0.8377 / 1.0902 | − / − / − / − / + |
| read | latency | ExactVec/kevy_high | 11.8133 | 14.9465 | 0.7960 | 0.7840 / 0.8706 / 0.7960 / 0.7799 / 0.9524 | − / − / − / − / − |
| mixed50 | throughput | ExactVec/kevy | 14.1146 | 10.9720 | 1.4554 | 1.4934 / 1.3936 / 1.5905 / 1.0941 / 1.4554 | + / + / + / + / + |
| mixed50 | throughput | ExactVec/kevy_high | 14.1146 | 10.6243 | 1.4033 | 1.4033 / 1.3529 / 1.5315 / 1.3117 / 1.4741 | + / + / + / + / + |
| mixed50 | sampled | ExactVec/kevy | 13.1914 | 9.3955 | 1.3891 | 1.5374 / 1.3412 / 1.2521 / 1.3891 / 1.6448 | + / + / + / + / + |
| mixed50 | sampled | ExactVec/kevy_high | 13.1914 | 11.2969 | 1.1256 | 1.0703 / 1.1256 / 1.3484 / 0.9770 / 1.3685 | + / + / + / − / + |
| mixed50 | latency | ExactVec/kevy | 8.6366 | 6.9810 | 1.2513 | 1.2513 / 1.1783 / 1.0852 / 1.4825 / 1.4929 | + / + / + / + / + |
| mixed50 | latency | ExactVec/kevy_high | 8.6366 | 7.8307 | 1.1029 | 1.0771 / 1.1029 / 0.9840 / 1.1149 / 1.3702 | + / + / − / + / + |

## route paired ratios

| Work | Shards | Pass | Ratio | TP | CPU | P99 | P99.9 (qualified pairs) | P99.9 per repeat |
|---|---:|---|---|---:|---:|---:|---:|---|
| miss | 1 | throughput | kevy_high/kevy | 1.0116 | 0.9883 | — | — (0/3) | — / — / — |
| miss | 1 | throughput | nazo_exact_low/f8_exact_vec | 0.9635 | 1.0413 | — | — (0/3) | — / — / — |
| miss | 1 | throughput | f8_exact_vec/kevy | 1.2981 | 0.7713 | — | — (0/3) | — / — / — |
| miss | 1 | throughput | f8_exact_vec/kevy_high | 1.3080 | 0.7590 | — | — (0/3) | — / — / — |
| miss | 64 | throughput | kevy_high/kevy | 1.5871 | 0.6403 | — | — (0/3) | — / — / — |
| miss | 64 | throughput | nazo_exact_low/f8_exact_vec | 0.5616 | 1.7611 | — | — (0/3) | — / — / — |
| miss | 64 | throughput | f8_exact_vec/kevy | 2.3836 | 0.4226 | — | — (0/3) | — / — / — |
| miss | 64 | throughput | f8_exact_vec/kevy_high | 1.5019 | 0.6600 | — | — (0/3) | — / — / — |
| miss | 256 | throughput | kevy_high/kevy | 2.2063 | 0.4599 | — | — (0/3) | — / — / — |
| miss | 256 | throughput | nazo_exact_low/f8_exact_vec | 0.3311 | 3.0662 | — | — (0/3) | — / — / — |
| miss | 256 | throughput | f8_exact_vec/kevy | 3.5570 | 0.2807 | — | — (0/3) | — / — / — |
| miss | 256 | throughput | f8_exact_vec/kevy_high | 1.5640 | 0.6383 | — | — (0/3) | — / — / — |
| read | 1 | throughput | kevy_high/kevy | 1.0631 | 0.9400 | — | — (0/3) | — / — / — |
| read | 1 | throughput | nazo_exact_low/f8_exact_vec | 1.0428 | 0.9674 | — | — (0/3) | — / — / — |
| read | 1 | throughput | f8_exact_vec/kevy | 0.6944 | 1.4428 | — | — (0/3) | — / — / — |
| read | 1 | throughput | f8_exact_vec/kevy_high | 0.6532 | 1.5349 | — | — (0/3) | — / — / — |
| read | 64 | throughput | kevy_high/kevy | 1.0659 | 0.9418 | — | — (0/3) | — / — / — |
| read | 64 | throughput | nazo_exact_low/f8_exact_vec | 0.9703 | 1.0233 | — | — (0/3) | — / — / — |
| read | 64 | throughput | f8_exact_vec/kevy | 1.1372 | 0.8784 | — | — (0/3) | — / — / — |
| read | 64 | throughput | f8_exact_vec/kevy_high | 1.2661 | 0.7897 | — | — (0/3) | — / — / — |
| read | 256 | throughput | kevy_high/kevy | 1.1114 | 0.8980 | — | — (0/3) | — / — / — |
| read | 256 | throughput | nazo_exact_low/f8_exact_vec | 0.7723 | 1.2984 | — | — (0/3) | — / — / — |
| read | 256 | throughput | f8_exact_vec/kevy | 1.5143 | 0.6626 | — | — (0/3) | — / — / — |
| read | 256 | throughput | f8_exact_vec/kevy_high | 1.3318 | 0.7533 | — | — (0/3) | — / — / — |

## complete paired ratios

| Work | Shards | Pass | Ratio | TP | CPU | P99 | P99.9 (qualified pairs) | P99.9 per repeat |
|---|---:|---|---|---:|---:|---:|---:|---|
| changing_write | 256 | sampled | kevy_high/kevy | 1.1400 | 0.8721 | 0.8318 | 0.9115 (5/5) | 1.1852 / 0.2001 / 0.9115 / 1.6930 / 0.4823 |
| changing_write | 256 | sampled | f8_exact_vec/kevy | 1.5433 | 0.6625 | 0.6361 | 0.1672 (5/5) | 0.1672 / 0.1580 / 0.1837 / 0.3879 / 0.1316 |
| changing_write | 256 | sampled | f8_exact_vec/kevy_high | 1.2830 | 0.8083 | 0.7781 | 0.2291 (5/5) | 0.1411 / 0.7896 / 0.2016 / 0.2291 / 0.2728 |
| changing_write | 256 | sampled | nazo/kevy_high | 1.1882 | 0.8591 | 0.8528 | 0.2669 (5/5) | 0.1462 / 0.7790 / 0.2669 / 0.2497 / 0.2820 |
| changing_write | 256 | sampled | nazo/kevy | 1.4048 | 0.7219 | 0.7055 | 0.1733 (5/5) | 0.1733 / 0.1559 / 0.2433 / 0.4228 / 0.1360 |
| changing_write | 256 | throughput | kevy_high/kevy | 1.0867 | 0.8587 | — | — (0/5) | — / — / — / — / — |
| changing_write | 256 | throughput | f8_exact_vec/kevy | 1.6630 | 0.6195 | — | — (0/5) | — / — / — / — / — |
| changing_write | 256 | throughput | f8_exact_vec/kevy_high | 1.3858 | 0.7374 | — | — (0/5) | — / — / — / — / — |
| changing_write | 256 | throughput | nazo/kevy_high | 1.1326 | 0.8968 | — | — (0/5) | — / — / — / — / — |
| changing_write | 256 | throughput | nazo/kevy | 1.3857 | 0.7245 | — | — (0/5) | — / — / — / — / — |
| mixed20 | 256 | sampled | kevy_high/kevy | 1.0314 | 0.9705 | 0.9667 | 1.4854 (5/5) | 1.8120 / 0.9197 / 0.9814 / 2.0007 / 1.4854 |
| mixed20 | 256 | sampled | f8_exact_vec/kevy | 1.2979 | 0.7828 | 0.7106 | 0.9761 (5/5) | 1.6638 / 0.7271 / 0.8330 / 1.6788 / 0.9761 |
| mixed20 | 256 | sampled | f8_exact_vec/kevy_high | 1.2614 | 0.7940 | 0.7328 | 0.8391 (5/5) | 0.9182 / 0.7905 / 0.8488 / 0.8391 / 0.6571 |
| mixed20 | 256 | sampled | nazo/kevy_high | 0.8272 | 1.2233 | 0.8039 | 1.0189 (5/5) | 1.1429 / 1.0190 / 1.0189 / 0.9739 / 0.9759 |
| mixed20 | 256 | sampled | nazo/kevy | 0.8740 | 1.1613 | 0.7906 | 1.4495 (5/5) | 2.0710 / 0.9372 / 1.0000 / 1.9486 / 1.4495 |
| mixed20 | 256 | throughput | kevy_high/kevy | 1.1899 | 0.8588 | — | — (0/5) | — / — / — / — / — |
| mixed20 | 256 | throughput | f8_exact_vec/kevy | 1.4701 | 0.6626 | — | — (0/5) | — / — / — / — / — |
| mixed20 | 256 | throughput | f8_exact_vec/kevy_high | 1.3572 | 0.7192 | — | — (0/5) | — / — / — / — / — |
| mixed20 | 256 | throughput | nazo/kevy_high | 0.8253 | 1.2197 | — | — (0/5) | — / — / — / — / — |
| mixed20 | 256 | throughput | nazo/kevy | 0.9005 | 1.1124 | — | — (0/5) | — / — / — / — / — |
| mixed50 | 256 | sampled | kevy_high/kevy | 1.2019 | 0.8287 | 0.8473 | 0.6330 (5/5) | 0.1758 / 1.2569 / 1.2333 / 0.1742 / 0.6330 |
| mixed50 | 256 | sampled | f8_exact_vec/kevy | 1.3891 | 0.7249 | 0.6697 | 0.2182 (5/5) | 0.1714 / 0.9734 / 0.2182 / 0.1669 / 0.4971 |
| mixed50 | 256 | sampled | f8_exact_vec/kevy_high | 1.1256 | 0.8998 | 0.7868 | 0.7853 (5/5) | 0.9751 / 0.7744 / 0.1769 / 0.9577 / 0.7853 |
| mixed50 | 256 | sampled | nazo/kevy_high | 0.9174 | 1.1096 | 0.8541 | 0.9846 (5/5) | 1.2316 / 0.8539 / 0.2007 / 5.1383 / 0.9846 |
| mixed50 | 256 | sampled | nazo/kevy | 1.1155 | 0.9195 | 0.7505 | 0.6232 (5/5) | 0.2165 / 1.0732 / 0.2476 / 0.8953 / 0.6232 |
| mixed50 | 256 | throughput | kevy_high/kevy | 1.0301 | 0.9647 | — | — (0/5) | — / — / — / — / — |
| mixed50 | 256 | throughput | f8_exact_vec/kevy | 1.4554 | 0.6869 | — | — (0/5) | — / — / — / — / — |
| mixed50 | 256 | throughput | f8_exact_vec/kevy_high | 1.4033 | 0.7155 | — | — (0/5) | — / — / — / — / — |
| mixed50 | 256 | throughput | nazo/kevy_high | 1.0348 | 0.9708 | — | — (0/5) | — / — / — / — / — |
| mixed50 | 256 | throughput | nazo/kevy | 1.0852 | 0.9366 | — | — (0/5) | — / — / — / — / — |
| read | 256 | sampled | kevy_high/kevy | 1.2236 | 0.8186 | 0.8957 | 0.7494 (5/5) | 0.6925 / 0.9276 / 0.7494 / 0.8752 / 0.4260 |
| read | 256 | sampled | f8_exact_vec/kevy | 1.1051 | 0.9047 | 1.2037 | 1.0579 (5/5) | 2.0563 / 1.0579 / 1.0475 / 2.2358 / 0.4692 |
| read | 256 | sampled | f8_exact_vec/kevy_high | 0.9032 | 1.1052 | 1.4038 | 1.3978 (5/5) | 2.9695 / 1.1404 / 1.3978 / 2.5547 / 1.1013 |
| read | 256 | sampled | nazo/kevy_high | 0.5631 | 1.7733 | 1.4244 | 2.6197 (5/5) | 4.4661 / 2.7660 / 2.6197 / 2.5705 / 2.4211 |
| read | 256 | sampled | nazo/kevy | 0.6890 | 1.4515 | 1.2648 | 2.2497 (5/5) | 3.0927 / 2.5658 / 1.9632 / 2.2497 / 1.0314 |
| read | 256 | throughput | kevy_high/kevy | 1.2585 | 0.7920 | — | — (0/5) | — / — / — / — / — |
| read | 256 | throughput | f8_exact_vec/kevy | 1.2388 | 0.8063 | — | — (0/5) | — / — / — / — / — |
| read | 256 | throughput | f8_exact_vec/kevy_high | 0.9675 | 1.0346 | — | — (0/5) | — / — / — / — / — |
| read | 256 | throughput | nazo/kevy_high | 0.5920 | 1.6806 | — | — (0/5) | — / — / — / — / — |
| read | 256 | throughput | nazo/kevy | 0.6618 | 1.5059 | — | — (0/5) | — / — / — / — / — |
| tx2 | 256 | sampled | kevy_high/kevy | 1.0417 | 0.9452 | 0.9646 | — (0/5) | — / — / — / — / — |
| tx2 | 256 | sampled | f8_exact_vec/kevy | 65.0269 | 0.0436 | 0.0077 | — (0/5) | — / — / — / — / — |
| tx2 | 256 | sampled | f8_exact_vec/kevy_high | 59.5632 | 0.0485 | 0.0080 | — (0/5) | — / — / — / — / — |
| tx2 | 256 | sampled | nazo/kevy_high | 59.6890 | 0.0487 | 0.0077 | — (0/5) | — / — / — / — / — |
| tx2 | 256 | sampled | nazo/kevy | 61.9195 | 0.0465 | 0.0079 | — (0/5) | — / — / — / — / — |
| tx2 | 256 | throughput | kevy_high/kevy | 1.0795 | 0.9373 | — | — (0/5) | — / — / — / — / — |
| tx2 | 256 | throughput | f8_exact_vec/kevy | 75.0757 | 0.0388 | — | — (0/5) | — / — / — / — / — |
| tx2 | 256 | throughput | f8_exact_vec/kevy_high | 67.6691 | 0.0428 | — | — (0/5) | — / — / — / — / — |
| tx2 | 256 | throughput | nazo/kevy_high | 72.5084 | 0.0402 | — | — (0/5) | — / — / — / — / — |
| tx2 | 256 | throughput | nazo/kevy | 78.2696 | 0.0377 | — | — (0/5) | — / — / — / — / — |

## sensitivity paired ratios

| Work | Shards | Pass | Ratio | TP | CPU | P99 | P99.9 (qualified pairs) | P99.9 per repeat |
|---|---:|---|---|---:|---:|---:|---:|---|
| mixed50 | 256 | latency | kevy_high/kevy | 1.1029 | 0.9049 | 0.8801 | 0.7199 (5/5) | 0.6107 / 0.7199 / 0.7677 / 0.1480 / 0.7612 |
| mixed50 | 256 | latency | f8_exact_vec/kevy | 1.2513 | 0.8024 | 0.6575 | 0.7775 (5/5) | 0.7775 / 0.8205 / 2.7594 / 0.1670 / 0.4812 |
| mixed50 | 256 | latency | f8_exact_vec/kevy_high | 1.1029 | 0.9334 | 0.7747 | 1.1397 (5/5) | 1.2730 / 1.1397 / 3.5942 / 1.1284 / 0.6322 |
| read | 256 | latency | kevy_high/kevy | 1.0741 | 0.9315 | 0.8851 | 0.8325 (5/5) | 0.7503 / 0.9156 / 1.0563 / 0.8325 / 0.7503 |
| read | 256 | latency | f8_exact_vec/kevy | 0.8377 | 1.1970 | 1.1695 | 1.0488 (5/5) | 1.0488 / 1.2672 / 2.5499 / 0.9987 / 0.9168 |
| read | 256 | latency | f8_exact_vec/kevy_high | 0.7960 | 1.2566 | 1.2794 | 1.3840 (5/5) | 1.3978 / 1.3840 / 2.4141 / 1.1997 / 1.2219 |

Exact role-specific values, extrema, paired signs and all raw repeats are in SUMMARY.json and the original per-process results. A missing P99.9 is not filled from another pass or aggregate.
