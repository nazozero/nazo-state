# C2 census independent numerical review

Reviewer: `/root/direct_native`, non-author/non-operator of the census and matrix; author of the direct-native engine. No store execution or build was run by this audit.

**All 100 process receipts and 600 phase records passed independent source/ELF, state, lifetime and accounting checks.** The auditor does not use the author validator or its success flag as an oracle. Both exact artifacts and every bound source were rehashed; the declared phase action sequence independently determines object and key states.

Plain tables contain all three repeats as **median [minimum, maximum]**. Counted rows have one diagnostic repeat; their timing does not establish engine performance. The sum of the five action phases includes real constructor/growth/removal/Drop work and clock bracketing, excludes the no-store baseline and excludes inter-phase validation/procfs work. It is not whole-process wall time and estimates no operation-latency percentile.

Requested/usable allocator bytes, public capacity and RSS/PSS are different observations. Residual live bytes are decomposed into action-phase net change and inter-phase observation net change; nonzero residuals are retained. An exact zero is reported as observed, not assumed. Allocator peaks describe API-visible blocks, excluding internal realloc overlap. Payload checks cover five declared live keys at insertion endpoints; every removed identity is checked, but no claim of complete all-key payload-byte validation follows.

The experiment remains an exploratory Linux GNU guest observation under blocked #35 physical/PMU admission. Counted glibc usable sizes use the declared un-interposed System premise.

- `plain`: 75 rows; ELF `ae29fc1d2872dcbc61dd50f67c746df353d3fdda608bf0122c24de844743d2ea`; raw `9d3557492204675c3d260119df4e53e5c7081bb994547fa06813721900bfcdca`.
- `counted`: 25 rows; ELF `fca916ceebf0be3122d854cfe5411f91734480201d26983fc3479e0cfcd15355`; raw `a410d9db8a0df1922dce79d84f6afebcb98bc689fe9a2808d07c59abdb60999b`.

## Plain scalar, initial N=4,096: phase wall ns per operation

| Phase | baseline | box | arena | direct | grouped-swiss |
| --- | ---: | ---: | ---: | ---: | ---: |
| construct-empty | 1602.000 [1424.000, 1900.000] | 6684.000 [4331.000, 30816.000] | 4812.000 [4504.000, 7102.000] | 5849.000 [5491.000, 6569.000] | 2083.000 [1914.000, 2134.000] |
| insert-n | 112.719 [81.990, 147.657] | 156.021 [134.840, 230.967] | 151.915 [128.290, 177.503] | 166.557 [160.800, 191.310] | 141.997 [105.068, 216.667] |
| insert-another-n | 95.532 [75.829, 184.682] | 103.254 [98.085, 116.719] | 141.461 [104.867, 146.550] | 162.403 [93.743, 188.238] | 94.740 [93.310, 174.555] |
| remove-all | 29.402 [28.185, 53.365] | 39.724 [39.197, 46.203] | 36.009 [33.783, 56.600] | 34.394 [30.777, 39.174] | 33.182 [32.455, 54.617] |
| drop-empty-store | 38654.000 [37053.000, 41055.000] | 21075.000 [20257.000, 21094.000] | 38946.000 [38685.000, 42420.000] | 43052.000 [39173.000, 44163.000] | 43274.000 [41937.000, 122838.000] |

## Plain scalar, initial N=65,536: phase wall ns per operation

| Phase | baseline | box | arena | direct | grouped-swiss |
| --- | ---: | ---: | ---: | ---: | ---: |
| construct-empty | 1590.000 [1484.000, 1629.000] | 4660.000 [4061.000, 5065.000] | 4934.000 [4742.000, 5192.000] | 5212.000 [5003.000, 6391.000] | 2020.000 [1936.000, 2205.000] |
| insert-n | 132.982 [124.610, 180.517] | 133.120 [128.948, 289.390] | 124.119 [119.117, 128.477] | 200.924 [181.495, 208.805] | 154.709 [145.278, 204.727] |
| insert-another-n | 286.603 [128.802, 769.190] | 181.050 [154.240, 809.476] | 158.164 [119.890, 237.076] | 231.411 [202.990, 271.540] | 210.385 [210.363, 219.630] |
| remove-all | 86.280 [58.491, 92.029] | 62.858 [57.333, 77.465] | 75.901 [60.221, 83.015] | 89.212 [77.231, 122.758] | 110.073 [91.046, 119.901] |
| drop-empty-store | 298256.000 [278399.000, 466806.000] | 2008313.000 [1661367.000, 3019546.000] | 696441.000 [685833.000, 963357.000] | 1294370.000 [1263525.000, 1436671.000] | 525366.000 [463393.000, 790953.000] |

## Plain owned64, initial N=4,096: phase wall ns per operation

| Phase | baseline | box | arena | direct | grouped-swiss |
| --- | ---: | ---: | ---: | ---: | ---: |
| construct-empty | 1605.000 [1382.000, 1879.000] | 4820.000 [4711.000, 4840.000] | 4391.000 [4065.000, 4527.000] | 6631.000 [4744.000, 8983.000] | 2305.000 [1934.000, 2375.000] |
| insert-n | 223.972 [222.495, 240.708] | 294.742 [175.479, 342.475] | 222.026 [185.695, 398.010] | 177.613 [149.215, 195.011] | 199.594 [165.010, 725.386] |
| insert-another-n | 151.803 [115.071, 189.660] | 193.265 [155.838, 264.941] | 164.012 [149.928, 172.151] | 168.527 [155.701, 591.542] | 234.405 [168.733, 254.669] |
| remove-all | 57.038 [33.905, 68.144] | 52.489 [44.364, 94.525] | 46.017 [45.522, 46.083] | 150.302 [46.615, 458.769] | 56.783 [48.510, 92.450] |
| drop-empty-store | 102743.000 [91554.000, 445053.000] | 38837.000 [38110.000, 43162.000] | 108286.000 [106432.000, 116357.000] | 62003.000 [40772.000, 62544.000] | 90258.000 [82782.000, 163402.000] |

## Plain owned64, initial N=65,536: phase wall ns per operation

| Phase | baseline | box | arena | direct | grouped-swiss |
| --- | ---: | ---: | ---: | ---: | ---: |
| construct-empty | 1755.000 [1643.000, 1998.000] | 4731.000 [4524.000, 4790.000] | 4670.000 [4289.000, 7754.000] | 5801.000 [4919.000, 6544.000] | 2082.000 [1941.000, 2292.000] |
| insert-n | 212.063 [162.590, 710.161] | 210.464 [187.248, 229.330] | 197.000 [171.719, 203.503] | 319.777 [291.142, 350.123] | 386.494 [305.716, 601.238] |
| insert-another-n | 253.742 [197.635, 683.053] | 260.965 [240.206, 277.700] | 212.385 [198.661, 222.289] | 359.779 [338.085, 376.008] | 521.058 [375.430, 608.938] |
| remove-all | 119.510 [74.546, 161.121] | 85.525 [80.589, 110.456] | 74.529 [74.025, 101.122] | 139.929 [117.288, 142.333] | 145.574 [110.690, 355.716] |
| drop-empty-store | 782494.000 [551206.000, 1178561.000] | 4331667.000 [4280595.000, 8226090.000] | 1074826.000 [1034428.000, 1156457.000] | 2104840.000 [1621789.000, 2322008.000] | 2882922.000 [2175245.000, 5628098.000] |

## Plain inline4096, initial N=4,096: phase wall ns per operation

| Phase | baseline | box | arena | direct | grouped-swiss |
| --- | ---: | ---: | ---: | ---: | ---: |
| construct-empty | 1626.000 [1351.000, 5278.000] | 4299.000 [4182.000, 4666.000] | 4380.000 [4154.000, 4631.000] | 93398.000 [78921.000, 194567.000] | 2049.000 [1863.000, 3698.000] |
| insert-n | 5983.127 [5740.650, 6794.708] | 1764.057 [1572.576, 2320.651] | 2511.325 [2349.808, 2543.735] | 7347.870 [6294.947, 9590.135] | 6557.951 [5574.380, 6801.408] |
| insert-another-n | 7715.877 [6335.042, 9222.618] | 1829.221 [1575.408, 2318.180] | 2399.953 [2143.931, 2678.498] | 11738.838 [7873.266, 16637.794] | 12503.885 [4859.014, 15048.113] |
| remove-all | 365.774 [342.767, 371.062] | 390.107 [348.095, 489.592] | 495.632 [465.398, 522.252] | 502.478 [483.893, 598.448] | 506.310 [405.773, 512.330] |
| drop-empty-store | 970986.000 [897808.000, 1371299.000] | 519640.000 [428475.000, 690231.000] | 1076854.000 [827968.000, 1113356.000] | 1785855.000 [1733955.000, 1859721.000] | 2249991.000 [1714894.000, 4153735.000] |

## Counted requested/usable live-byte balances

All columns below subtract that process's no-store baseline. `Action net` sums only the five actual action intervals; the remaining difference is the observed inter-phase net. None of these live endpoints is the peak.

| Kind | Shape | Initial N | Requested after growth | Requested after remove | Requested after Drop | Requested action net | Usable after growth | Usable after remove | Usable after Drop | Usable action net |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| arena | inline4096 | 4096 | 49037312 | 49037312 | 0 | 0 | 49103032 | 49103032 | 0 | 0 |
| baseline | inline4096 | 4096 | 67782912 | 67782912 | 0 | 0 | 67831560 | 67831560 | 0 | 0 |
| box | inline4096 | 4096 | 34213888 | 331776 | 0 | 0 | 34214344 | 332184 | 0 | 0 |
| direct | inline4096 | 4096 | 67962880 | 67962880 | 0 | 0 | 68027736 | 68027736 | 0 | 0 |
| grouped-swiss | inline4096 | 4096 | 97448448 | 97448448 | 0 | 0 | 97450184 | 97450184 | 0 | 0 |
| arena | owned64 | 4096 | 1609728 | 1085440 | 0 | 0 | 1676280 | 1085992 | 0 | 0 |
| baseline | owned64 | 4096 | 1591552 | 1067264 | 0 | 0 | 1657336 | 1067400 | 0 | 0 |
| box | owned64 | 4096 | 1380352 | 331776 | 0 | 0 | 1512200 | 332168 | 0 | 0 |
| direct | owned64 | 4096 | 1902592 | 1378304 | 0 | 0 | 1969080 | 1378696 | 0 | 0 |
| grouped-swiss | owned64 | 4096 | 2068992 | 1544704 | 0 | 0 | 2136328 | 1546440 | 0 | 0 |
| arena | owned64 | 65536 | 25694208 | 17305600 | 0 | 0 | 26873560 | 17435720 | 0 | 0 |
| baseline | owned64 | 65536 | 25430272 | 17041664 | 0 | 0 | 26544056 | 17106696 | 0 | 0 |
| box | owned64 | 65536 | 22024192 | 5246976 | 0 | 0 | 24186824 | 5311752 | 0 | 0 |
| direct | owned64 | 65536 | 30410752 | 22022144 | 0 | 0 | 31525016 | 22087000 | 0 | 0 |
| grouped-swiss | owned64 | 65536 | 33073152 | 24684544 | 0 | 0 | 34145896 | 24708360 | 0 | 0 |
| arena | scalar | 4096 | 897024 | 897024 | 0 | 0 | 897624 | 897624 | 0 | 0 |
| baseline | scalar | 4096 | 805120 | 805120 | 0 | 0 | 805256 | 805256 | 0 | 0 |
| box | scalar | 4096 | 724992 | 331776 | 0 | 0 | 791992 | 332184 | 0 | 0 |
| direct | scalar | 4096 | 1116160 | 1116160 | 0 | 0 | 1116616 | 1116616 | 0 | 0 |
| grouped-swiss | scalar | 4096 | 1167872 | 1167872 | 0 | 0 | 1169624 | 1169624 | 0 | 0 |
| arena | scalar | 65536 | 14290944 | 14290944 | 0 | 0 | 14404936 | 14404936 | 0 | 0 |
| baseline | scalar | 65536 | 12847360 | 12847360 | 0 | 0 | 12908336 | 12908336 | 0 | 0 |
| box | scalar | 65536 | 11538432 | 5246976 | 0 | 0 | 12653544 | 5311832 | 0 | 0 |
| direct | scalar | 65536 | 17827840 | 17827840 | 0 | 0 | 17892728 | 17892728 | 0 | 0 |
| grouped-swiss | scalar | 65536 | 18655232 | 18655232 | 0 | 0 | 18679048 | 18679048 | 0 | 0 |
