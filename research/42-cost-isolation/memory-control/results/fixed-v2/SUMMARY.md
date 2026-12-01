# Fixed same-PID memory control

All ratios use the geometric mean of the two test phases divided by the two A phases in the same four-slot block.

| Callers | Workload | Block | Pair | Throughput ratio | CPU/op ratio | Minimum CPU window (ms) |
|---:|---|---:|---|---:|---:|---:|
| 1 | read | 0 | A_vs_B | 1.022079 | 0.978423 | 79.814 |
| 1 | read | 0 | A_vs_C | 0.861966 | 1.046898 | 81.018 |
| 1 | read | 0 | A_vs_D | 0.990870 | 1.009268 | 80.527 |
| 1 | changing_write | 0 | A_vs_B | 1.002104 | 0.997938 | 121.181 |
| 1 | changing_write | 0 | A_vs_C | 1.004029 | 0.995906 | 119.087 |
| 1 | changing_write | 0 | A_vs_D | 1.022690 | 0.977815 | 118.474 |
| 1 | mixed50 | 0 | A_vs_B | 1.021370 | 0.979094 | 108.256 |
| 1 | mixed50 | 0 | A_vs_C | 0.979886 | 1.020446 | 103.993 |
| 1 | mixed50 | 0 | A_vs_D | 1.074060 | 0.931058 | 109.256 |
| 1 | tx2 | 0 | A_vs_B | 0.935003 | 1.069298 | 299.600 |
| 1 | tx2 | 0 | A_vs_C | 0.966707 | 1.035091 | 308.273 |
| 1 | tx2 | 0 | A_vs_D | 1.078396 | 0.938810 | 275.432 |
| 1 | read | 1 | A_vs_B | 1.005857 | 0.994073 | 79.633 |
| 1 | read | 1 | A_vs_C | 0.989497 | 1.010476 | 79.181 |
| 1 | read | 1 | A_vs_D | 1.036815 | 0.964320 | 79.269 |
| 1 | changing_write | 1 | A_vs_B | 1.017812 | 0.997863 | 118.140 |
| 1 | changing_write | 1 | A_vs_C | 0.995172 | 1.004691 | 120.267 |
| 1 | changing_write | 1 | A_vs_D | 1.034931 | 0.965191 | 117.971 |
| 1 | mixed50 | 1 | A_vs_B | 1.024453 | 0.976140 | 103.066 |
| 1 | mixed50 | 1 | A_vs_C | 1.041154 | 0.960423 | 99.328 |
| 1 | mixed50 | 1 | A_vs_D | 1.149054 | 0.933089 | 99.498 |
| 1 | tx2 | 1 | A_vs_B | 1.008332 | 0.991711 | 274.470 |
| 1 | tx2 | 1 | A_vs_C | 0.952236 | 1.045831 | 280.223 |
| 1 | tx2 | 1 | A_vs_D | 1.122335 | 0.890878 | 279.473 |
| 1 | read | 2 | A_vs_B | 1.051568 | 0.951533 | 85.030 |
| 1 | read | 2 | A_vs_C | 0.922129 | 1.084626 | 90.529 |
| 1 | read | 2 | A_vs_D | 0.996572 | 1.003264 | 84.126 |
| 1 | changing_write | 2 | A_vs_B | 0.985137 | 1.014982 | 122.111 |
| 1 | changing_write | 2 | A_vs_C | 1.022428 | 0.961770 | 117.615 |
| 1 | changing_write | 2 | A_vs_D | 1.162059 | 0.860373 | 118.561 |
| 1 | mixed50 | 2 | A_vs_B | 1.003502 | 0.996327 | 100.107 |
| 1 | mixed50 | 2 | A_vs_C | 0.951292 | 1.050965 | 99.842 |
| 1 | mixed50 | 2 | A_vs_D | 1.007818 | 0.992253 | 98.471 |
| 1 | tx2 | 2 | A_vs_B | 1.076809 | 0.928674 | 322.348 |
| 1 | tx2 | 2 | A_vs_C | 1.024712 | 0.975879 | 324.341 |
| 1 | tx2 | 2 | A_vs_D | 0.975043 | 1.005939 | 279.608 |
| 4 | read | 0 | A_vs_B | 1.020426 | 0.927265 | 693.716 |
| 4 | read | 0 | A_vs_C | 0.998533 | 1.081457 | 732.781 |
| 4 | read | 0 | A_vs_D | 0.921686 | 1.189058 | 662.120 |
| 4 | changing_write | 0 | A_vs_B | 1.037017 | 0.908372 | 1077.459 |
| 4 | changing_write | 0 | A_vs_C | 0.866509 | 1.231859 | 982.040 |
| 4 | changing_write | 0 | A_vs_D | 0.874560 | 1.159742 | 980.295 |
| 4 | mixed50 | 0 | A_vs_B | 0.856330 | 1.112530 | 718.387 |
| 4 | mixed50 | 0 | A_vs_C | 1.210369 | 0.891379 | 628.611 |
| 4 | mixed50 | 0 | A_vs_D | 0.994601 | 1.045597 | 607.266 |
| 4 | tx2 | 0 | A_vs_B | 0.922913 | 1.066160 | 1623.560 |
| 4 | tx2 | 0 | A_vs_C | 1.271323 | 0.815448 | 1899.426 |
| 4 | tx2 | 0 | A_vs_D | 0.876863 | 1.153612 | 1765.223 |
| 4 | read | 1 | A_vs_B | 1.139903 | 0.890002 | 414.341 |
| 4 | read | 1 | A_vs_C | 0.920704 | 1.076363 | 565.152 |
| 4 | read | 1 | A_vs_D | 1.015236 | 1.109617 | 518.395 |
| 4 | changing_write | 1 | A_vs_B | 0.975111 | 0.994408 | 700.799 |
| 4 | changing_write | 1 | A_vs_C | 1.091622 | 0.894909 | 878.366 |
| 4 | changing_write | 1 | A_vs_D | 1.058528 | 0.930269 | 1029.069 |
| 4 | mixed50 | 1 | A_vs_B | 1.111303 | 0.879224 | 1071.590 |
| 4 | mixed50 | 1 | A_vs_C | 1.106582 | 0.892362 | 696.602 |
| 4 | mixed50 | 1 | A_vs_D | 1.148981 | 0.863004 | 1091.581 |
| 4 | tx2 | 1 | A_vs_B | 0.887783 | 1.116507 | 1761.443 |
| 4 | tx2 | 1 | A_vs_C | 1.018764 | 1.018499 | 2381.292 |
| 4 | tx2 | 1 | A_vs_D | 0.702199 | 1.415000 | 1680.610 |
| 4 | read | 2 | A_vs_B | 0.743458 | 1.199825 | 413.413 |
| 4 | read | 2 | A_vs_C | 0.962027 | 1.041326 | 432.242 |
| 4 | read | 2 | A_vs_D | 0.989457 | 0.966527 | 475.891 |
| 4 | changing_write | 2 | A_vs_B | 0.964376 | 0.947387 | 896.257 |
| 4 | changing_write | 2 | A_vs_C | 1.002726 | 1.023789 | 708.153 |
| 4 | changing_write | 2 | A_vs_D | 1.282377 | 0.706839 | 987.570 |
| 4 | mixed50 | 2 | A_vs_B | 0.853611 | 1.146491 | 645.632 |
| 4 | mixed50 | 2 | A_vs_C | 0.882812 | 1.059705 | 652.648 |
| 4 | mixed50 | 2 | A_vs_D | 0.815934 | 1.207153 | 871.012 |
| 4 | tx2 | 2 | A_vs_B | 0.900295 | 1.090176 | 1566.657 |
| 4 | tx2 | 2 | A_vs_C | 0.946957 | 1.129582 | 1978.839 |
| 4 | tx2 | 2 | A_vs_D | 0.959948 | 1.015100 | 1626.556 |

A and C are complete duplicate definitions of baseline source. B is complete P2 source. D is the reader-reservation prototype using ordinary Exclusive access. All four live stores share a cloned RandomState and identical verified shard/bucket/capacity layouts. Compiler code folding may merge identical A/C instructions.

All fixed observations are retained. A/C is a mechanism control, not a numerical correction applied to A/B. No statistical zero-regression claim or production acceptance follows from this diagnostic.
