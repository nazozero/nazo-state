# Fixed same-PID memory control

All ratios use the geometric mean of the two test phases divided by the two A phases in the same four-slot block.

| Callers | Workload | Block | Pair | Throughput ratio | CPU/op ratio | Minimum CPU window (ms) |
|---:|---|---:|---|---:|---:|---:|
| 1 | read | 0 | A_vs_B | 0.997673 | 1.002303 | 80.774 |
| 1 | read | 0 | A_vs_C | 0.952183 | 1.049677 | 79.859 |
| 1 | changing_write | 0 | A_vs_B | 0.979167 | 1.021305 | 125.282 |
| 1 | changing_write | 0 | A_vs_C | 1.284484 | 0.778512 | 119.049 |
| 1 | mixed50 | 0 | A_vs_B | 1.085163 | 0.974603 | 98.863 |
| 1 | mixed50 | 0 | A_vs_C | 0.986168 | 1.014113 | 98.773 |
| 1 | tx2 | 0 | A_vs_B | 1.157848 | 0.863493 | 234.068 |
| 1 | tx2 | 0 | A_vs_C | 0.958423 | 1.043230 | 292.813 |
| 4 | read | 0 | A_vs_B | 1.143071 | 0.901769 | 416.340 |
| 4 | read | 0 | A_vs_C | 0.874614 | 1.152147 | 415.005 |
| 4 | changing_write | 0 | A_vs_B | 0.717047 | 1.274252 | 698.884 |
| 4 | changing_write | 0 | A_vs_C | 1.255388 | 0.814489 | 714.925 |
| 4 | mixed50 | 0 | A_vs_B | 1.005130 | 1.036564 | 775.083 |
| 4 | mixed50 | 0 | A_vs_C | 1.009057 | 0.990239 | 1374.123 |
| 4 | tx2 | 0 | A_vs_B | 1.388290 | 0.714103 | 1352.865 |
| 4 | tx2 | 0 | A_vs_C | 0.781496 | 1.170729 | 1550.027 |
| 4 | read | 1 | A_vs_B | 0.845837 | 1.322117 | 570.813 |
| 4 | read | 1 | A_vs_C | 1.508361 | 0.689683 | 454.062 |
| 4 | changing_write | 1 | A_vs_B | 1.010840 | 0.923232 | 716.531 |
| 4 | changing_write | 1 | A_vs_C | 1.477163 | 0.776979 | 714.048 |
| 4 | mixed50 | 1 | A_vs_B | 1.130436 | 0.962742 | 603.107 |
| 4 | mixed50 | 1 | A_vs_C | 1.346544 | 0.827923 | 597.929 |
| 4 | tx2 | 1 | A_vs_B | 1.157951 | 0.877746 | 1294.330 |
| 4 | tx2 | 1 | A_vs_C | 0.991009 | 1.027763 | 2844.433 |
| 1 | read | 1 | A_vs_B | 0.972024 | 1.029138 | 89.981 |
| 1 | read | 1 | A_vs_C | 0.805933 | 1.184361 | 81.673 |
| 1 | changing_write | 1 | A_vs_B | 1.020462 | 0.979968 | 118.394 |
| 1 | changing_write | 1 | A_vs_C | 1.003298 | 0.997257 | 119.970 |
| 1 | mixed50 | 1 | A_vs_B | 0.995375 | 1.004621 | 97.227 |
| 1 | mixed50 | 1 | A_vs_C | 0.993095 | 1.007080 | 97.068 |
| 1 | tx2 | 1 | A_vs_B | 1.266304 | 0.789563 | 221.870 |
| 1 | tx2 | 1 | A_vs_C | 1.049351 | 0.969872 | 282.426 |
| 1 | read | 2 | A_vs_B | 0.982988 | 1.016999 | 85.339 |
| 1 | read | 2 | A_vs_C | 0.996935 | 1.002846 | 87.915 |
| 1 | changing_write | 2 | A_vs_B | 1.042642 | 0.958721 | 123.559 |
| 1 | changing_write | 2 | A_vs_C | 1.553049 | 0.666259 | 121.981 |
| 1 | mixed50 | 2 | A_vs_B | 1.021453 | 0.979065 | 101.075 |
| 1 | mixed50 | 2 | A_vs_C | 1.037458 | 0.964033 | 99.892 |
| 1 | tx2 | 2 | A_vs_B | 1.217464 | 0.804630 | 247.181 |
| 1 | tx2 | 2 | A_vs_C | 1.025924 | 0.994381 | 297.140 |
| 4 | read | 2 | A_vs_B | 1.054383 | 0.877632 | 564.895 |
| 4 | read | 2 | A_vs_C | 1.135926 | 0.809406 | 548.505 |
| 4 | changing_write | 2 | A_vs_B | 0.689161 | 1.517958 | 716.679 |
| 4 | changing_write | 2 | A_vs_C | 0.778117 | 1.186011 | 713.471 |
| 4 | mixed50 | 2 | A_vs_B | 0.944747 | 1.041068 | 591.878 |
| 4 | mixed50 | 2 | A_vs_C | 0.984476 | 0.999422 | 627.365 |
| 4 | tx2 | 2 | A_vs_B | 1.257492 | 0.790230 | 1526.698 |
| 4 | tx2 | 2 | A_vs_C | 1.196973 | 0.861577 | 1695.346 |
| 4 | read | 3 | A_vs_B | 1.061209 | 0.930512 | 485.090 |
| 4 | read | 3 | A_vs_C | 0.921673 | 1.024458 | 516.234 |
| 4 | changing_write | 3 | A_vs_B | 1.191228 | 0.872885 | 772.623 |
| 4 | changing_write | 3 | A_vs_C | 1.097993 | 0.969655 | 692.075 |
| 4 | mixed50 | 3 | A_vs_B | 0.957718 | 0.965679 | 924.495 |
| 4 | mixed50 | 3 | A_vs_C | 1.401444 | 0.728770 | 728.884 |
| 4 | tx2 | 3 | A_vs_B | 0.974811 | 0.943382 | 1414.976 |
| 4 | tx2 | 3 | A_vs_C | 0.926857 | 1.038321 | 1571.962 |
| 1 | read | 3 | A_vs_B | 1.052420 | 0.950106 | 80.819 |
| 1 | read | 3 | A_vs_C | 0.985947 | 1.014373 | 81.384 |
| 1 | changing_write | 3 | A_vs_B | 0.858780 | 1.115253 | 116.509 |
| 1 | changing_write | 3 | A_vs_C | 1.056092 | 0.946731 | 115.889 |
| 1 | mixed50 | 3 | A_vs_B | 0.924782 | 1.081287 | 102.546 |
| 1 | mixed50 | 3 | A_vs_C | 0.933100 | 1.071710 | 100.322 |
| 1 | tx2 | 3 | A_vs_B | 1.255971 | 0.811099 | 252.558 |
| 1 | tx2 | 3 | A_vs_C | 0.986849 | 1.013429 | 312.428 |
| 1 | read | 4 | A_vs_B | 0.996042 | 1.003999 | 81.612 |
| 1 | read | 4 | A_vs_C | 1.204712 | 0.892709 | 80.937 |
| 1 | changing_write | 4 | A_vs_B | 1.008722 | 0.991454 | 115.433 |
| 1 | changing_write | 4 | A_vs_C | 1.002433 | 0.997617 | 114.738 |
| 1 | mixed50 | 4 | A_vs_B | 0.989466 | 1.010766 | 100.506 |
| 1 | mixed50 | 4 | A_vs_C | 0.923549 | 1.027858 | 99.565 |
| 1 | tx2 | 4 | A_vs_B | 1.245491 | 0.803097 | 233.752 |
| 1 | tx2 | 4 | A_vs_C | 0.949187 | 1.030863 | 287.592 |
| 4 | read | 4 | A_vs_B | 0.961950 | 1.064592 | 631.513 |
| 4 | read | 4 | A_vs_C | 1.008831 | 1.011509 | 810.650 |
| 4 | changing_write | 4 | A_vs_B | 1.153847 | 0.893541 | 1176.285 |
| 4 | changing_write | 4 | A_vs_C | 1.299491 | 0.838193 | 774.588 |
| 4 | mixed50 | 4 | A_vs_B | 1.224375 | 0.805673 | 783.721 |
| 4 | mixed50 | 4 | A_vs_C | 1.431814 | 0.709512 | 642.692 |
| 4 | tx2 | 4 | A_vs_B | 1.231290 | 0.831903 | 1409.755 |
| 4 | tx2 | 4 | A_vs_C | 1.734600 | 0.627673 | 1592.699 |

A and C are complete duplicate definitions of baseline source. B is the complete fixed lazy-transaction-clock candidate source. All three live stores in each independent PID share a cloned RandomState and identical verified shard/bucket/capacity layouts. Compiler code folding may merge identical A/C instructions.

All fixed observations are retained. A/C is a mechanism control, not a numerical correction applied to A/B. Explicit worker affinity is recorded separately and does not establish physical CPU isolation. No statistical zero-regression claim or production acceptance follows from this diagnostic.
