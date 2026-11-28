# Recomputed component measurements

All times below are medians in milliseconds. Active time includes all requested
updates and cleanup. Lifecycle adds the same run's mandatory final drainage
before taking its median. Setup is separately reported in the complete table.

These are fixed-slot sequential component results, not whole-engine results.
No originality, production tail latency or hardware-counter claim follows.

## Candidate against strongest measured control

Ratios are candidate time / control time; smaller than 1 means candidate is faster.

| Slots | Scenario | Best active control | Control ms | Coverage ms | Ratio | Best lifecycle control | Control ms | Coverage ms | Ratio |
|---:|---|---|---:|---:|---:|---|---:|---:|---:|
| 1,048,576 | dense_renew | scan | 11.920517 | 15.786090 | 1.324 | scan | 16.148389 | 24.583262 | 1.522 |
| 1,048,576 | hot_renew | lazy_tree | 12.806582 | 17.897635 | 1.398 | block_tree | 19.325952 | 26.678381 | 1.380 |
| 1,048,576 | sparse_occupancy | occupancy_tree | 12.099766 | 14.336686 | 1.185 | occupancy_tree | 13.771469 | 16.805847 | 1.220 |

## Coverage ablation and exact work

Compare coverage to the same group-tree geometry, without its bitmap/minimum.

| Slots | Scenario | Coverage / block-tree active | Coverage / block-tree lifecycle | Coverage active record reads | Block-tree active record reads | Coverage metadata bytes | Block-tree metadata bytes |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1,048,576 | dense_renew | 1.215 | 1.274 | 0 | 3,145,728 | 655,360 | 262,144 |
| 1,048,576 | hot_renew | 1.293 | 1.380 | 4,096 | 4,096 | 655,360 | 262,144 |
| 1,048,576 | sparse_occupancy | 0.225 | 0.261 | 0 | 67,108,864 | 655,360 | 262,144 |

## Complete medians and dispersion

MAD/median is median absolute deviation of active time divided by its median.
Range is all retained repetitions; no outliers were removed.

| Slots | Scenario | Variant | Active ms | Lifecycle ms | Setup ms | Set ms | Cleanup ms | Largest cleanup median ms | Drain ms | Active MAD / median | Active min–max ms |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1,048,576 | dense_renew | active_heap | 120.189402 | 134.881432 | 11.922784 | 120.186854 | 0.000718 | 0.000305 | 16.412199 | 3.152% | 115.119590–136.435681 |
| 1,048,576 | dense_renew | adaptive_heap | 54.370720 | 73.839962 | 19.581163 | 12.830683 | 40.016760 | 14.381721 | 20.736898 | 7.031% | 48.109447–60.887505 |
| 1,048,576 | dense_renew | block_scan | 14.119836 | 18.076846 | 1.786208 | 10.984369 | 2.802988 | 1.182046 | 4.001693 | 10.742% | 11.090047–17.656083 |
| 1,048,576 | dense_renew | block_tree | 12.997602 | 19.297964 | 2.015205 | 10.203710 | 2.622044 | 1.059491 | 5.137009 | 12.556% | 11.174514–17.425707 |
| 1,048,576 | dense_renew | coverage_tree | 15.786090 | 24.583262 | 8.044402 | 15.783199 | 0.001250 | 0.000564 | 9.497329 | 13.387% | 13.672753–25.748781 |
| 1,048,576 | dense_renew | eager_heap | 123.312933 | 318.053660 | 15.315228 | 123.310630 | 0.000622 | 0.000250 | 197.047588 | 3.939% | 116.203793–160.727919 |
| 1,048,576 | dense_renew | eager_tree | 22.637611 | 41.203317 | 6.902539 | 22.634859 | 0.001415 | 0.000694 | 18.752601 | 15.033% | 18.163503–30.380834 |
| 1,048,576 | dense_renew | lazy_heap | 569.340097 | 757.857767 | 17.585718 | 20.022823 | 547.355472 | 190.477543 | 194.557704 | 2.331% | 546.865818–616.253531 |
| 1,048,576 | dense_renew | lazy_tree | 42.417082 | 60.455355 | 12.451817 | 8.218536 | 33.152112 | 11.785016 | 19.496131 | 9.038% | 37.546034–49.316388 |
| 1,048,576 | dense_renew | occupancy_tree | 21.655022 | 29.066407 | 7.198793 | 16.673804 | 4.982149 | 2.001292 | 7.105970 | 3.894% | 19.239367–27.066460 |
| 1,048,576 | dense_renew | scan | 11.920517 | 16.148389 | 2.212550 | 8.890881 | 2.801839 | 1.096700 | 4.227872 | 7.418% | 9.393626–13.505843 |
| 1,048,576 | hot_renew | active_heap | 25.974733 | 38.290943 | 12.333352 | 25.960529 | 0.004960 | 0.000323 | 13.150319 | 11.310% | 21.865758–36.975157 |
| 1,048,576 | hot_renew | adaptive_heap | 16.783796 | 39.144240 | 18.062356 | 16.768775 | 0.006803 | 0.000476 | 21.221394 | 9.146% | 14.156755–67.027971 |
| 1,048,576 | hot_renew | block_scan | 15.288061 | 19.668555 | 1.979472 | 14.703676 | 0.570177 | 0.082830 | 4.384152 | 12.522% | 12.412696–23.242577 |
| 1,048,576 | hot_renew | block_tree | 13.845422 | 19.325952 | 1.987921 | 13.540065 | 0.019431 | 0.000962 | 4.990863 | 14.711% | 10.795147–17.443522 |
| 1,048,576 | hot_renew | coverage_tree | 17.897635 | 26.678381 | 7.167448 | 17.864259 | 0.025009 | 0.001258 | 8.920581 | 9.173% | 15.047389–26.930029 |
| 1,048,576 | hot_renew | eager_heap | 28.697632 | 262.203435 | 15.347737 | 28.683542 | 0.006471 | 0.000415 | 221.203315 | 13.561% | 22.922522–41.000120 |
| 1,048,576 | hot_renew | eager_tree | 259.371255 | 289.354748 | 8.315521 | 259.340124 | 0.016441 | 0.000705 | 24.799436 | 4.558% | 246.026055–349.549199 |
| 1,048,576 | hot_renew | lazy_heap | 16.112391 | 214.268485 | 19.024055 | 16.095765 | 0.007416 | 0.000446 | 196.656332 | 17.184% | 12.795965–21.450971 |
| 1,048,576 | hot_renew | lazy_tree | 12.806582 | 33.819162 | 15.699692 | 12.775135 | 0.023272 | 0.000892 | 19.797051 | 4.615% | 11.799355–21.323170 |
| 1,048,576 | hot_renew | occupancy_tree | 20.537475 | 28.788587 | 6.619853 | 20.505079 | 0.024826 | 0.000876 | 7.998395 | 6.821% | 18.143560–24.970606 |
| 1,048,576 | hot_renew | scan | 76.034588 | 84.147083 | 2.064966 | 13.808114 | 63.977264 | 3.320845 | 5.191066 | 6.713% | 66.425805–133.142573 |
| 1,048,576 | sparse_occupancy | active_heap | 19.847339 | 20.262766 | 7.123223 | 19.830228 | 0.003935 | 0.000240 | 0.416307 | 1.941% | 18.108416–20.697589 |
| 1,048,576 | sparse_occupancy | adaptive_heap | 173.673920 | 176.330545 | 20.776658 | 18.358122 | 157.936554 | 4.023167 | 2.553660 | 4.126% | 164.447815–211.437369 |
| 1,048,576 | sparse_occupancy | block_scan | 81.190119 | 82.106649 | 1.851109 | 10.226288 | 69.330636 | 1.881558 | 0.934769 | 8.726% | 66.567129–93.838814 |
| 1,048,576 | sparse_occupancy | block_tree | 63.743592 | 64.481664 | 1.810971 | 10.405072 | 52.303638 | 1.536435 | 0.780943 | 8.115% | 58.490830–79.069945 |
| 1,048,576 | sparse_occupancy | coverage_tree | 14.336686 | 16.805847 | 8.579463 | 14.317819 | 0.007197 | 0.000650 | 2.012802 | 12.936% | 11.325641–17.565410 |
| 1,048,576 | sparse_occupancy | eager_heap | 21.003017 | 23.427814 | 18.125912 | 20.965466 | 0.005298 | 0.000256 | 2.376114 | 4.526% | 18.745629–23.020385 |
| 1,048,576 | sparse_occupancy | eager_tree | 47.211491 | 48.975465 | 8.301609 | 47.173360 | 0.013438 | 0.000659 | 1.668710 | 2.456% | 44.083880–51.607932 |
| 1,048,576 | sparse_occupancy | lazy_heap | 163.893849 | 166.063590 | 16.347587 | 17.491857 | 146.423436 | 5.223635 | 2.439713 | 3.551% | 153.734878–233.664239 |
| 1,048,576 | sparse_occupancy | lazy_tree | 116.446475 | 117.985409 | 12.619061 | 16.118727 | 99.868413 | 2.404073 | 1.675107 | 15.061% | 96.549149–140.801263 |
| 1,048,576 | sparse_occupancy | occupancy_tree | 12.099766 | 13.771469 | 2.719101 | 12.082201 | 0.005401 | 0.000402 | 1.731977 | 8.190% | 9.633550–17.464975 |
| 1,048,576 | sparse_occupancy | scan | 67.954441 | 68.939578 | 1.919052 | 9.440012 | 58.175530 | 1.613634 | 0.921662 | 1.200% | 64.810489–74.205937 |
