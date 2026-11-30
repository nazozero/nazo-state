# Independent P9 numerical review

Observed complete records: **330/330**; validated timed public calls: **183,900,000**; strict CPU qualified: **330/330**.

Campaign complete: **True**. Artifact/arithmetic valid: **True**. This final snapshot has no missing receipts, unfinished attempts, or observed failures. The general classification rule is conditional: if a receipt remains attempted, it represents in-progress or unreported completion, not an observed failure.

This independent reader executes no benchmark and imports no producer summarizer. It verifies frozen current/Git inputs, original ELFs where available, lossless raw archives, exact role counts, cumulative-bin nearest-rank quantiles, the predeclared raw CPU invariants and direct matched-repeat ratios.

| Case | Throughput candidate/F8 | Raw CPU/op candidate/F8 | Read P99 / P99.9 | Write P99 / P99.9 |
| --- | ---: | ---: | ---: | ---: |
| ordinary-mixed50-1 | 0.961794 [0.776369, 1.30033] | 1.03966 [0.775604, 1.28835] | 1.03621 [0.838969, 1.17212] / 1.19417 [1.04756, 2.26521] | 1.04992 [0.889236, 1.20167] / 1.41384 [1.37425, 1.44534] |
| ordinary-mixed20-8 | 0.915485 [0.753385, 2.01533] | 0.594983 [0.584442, 1.20268] | 0.845288 [0.731744, 1.0428] / 0.615385 [0.403596, 1.22875] | 0.789123 [0.763547, 1.03367] / 0.782733 [0.358546, 1.17479] |
| ordinary-mixed50-8 | 1.28494 [1.12883, 2.07965] | 0.819383 [0.449638, 0.83456] | 0.98613 [0.843081, 1.33275] / 1.05609 [0.624851, 1.9513] | 0.962547 [0.941246, 1.22942] / 1.12417 [0.686416, 5.12184] |
| ordinary-read-8 | 1.61831 [0.474137, 2.1709] | 0.72908 [0.596978, 1.63361] | 1.02444 [0.867454, 1.13093] / 1.03384 [0.188114, 1.19334] | unavailable / unavailable |
| keep-pair-vec64-hot | 3.0345 [2.32855, 3.55664] | 0.552083 [0.45676, 0.703279] | 0.645835 [0.566802, 0.662891] / 0.526027 [0.091462, 0.555824] | 0.6342 [0.564788, 0.664419] / 0.5253 [0.0914225, 0.5396] |
| point-pair-vec64-hot | 17.7734 [15.7202, 18.1272] | 0.110296 [0.107314, 0.120375] | 0.0295145 [0.0188698, 0.030257] / 0.0238179 [0.0225161, 0.0250364] | 0.235889 [0.155737, 0.264578] / 0.0607785 [0.0587739, 0.0747096] |
| point-pair-vec64-shard | 7.60682 [5.91895, 11.7494] | 0.222003 [0.151059, 0.283066] | 0.0211217 [0.0148163, 0.0237213] / 0.0164871 [0.0134654, 0.0184569] | 0.154249 [0.132352, 0.202403] / 0.0475224 [0.0389725, 0.0508322] |
| point-pair-vec64-uniform | 1.69891 [1.11307, 2.21388] | 0.795285 [0.531175, 0.951278] | 0.968799 [0.968661, 1.02497] / 0.992532 [0.744161, 2.80247] | 0.935 [0.929142, 1.02415] / 0.635099 [0.555441, 0.816967] |
| point-pair-vec64-disjoint | 0.982311 [0.871984, 1.07853] | 1.0243 [0.853387, 1.07592] | 0.989011 [0.9, 1] / 1.005 [0.857143, 1.1105] | 0.862069 [0.76412, 1.044] / 1.02268 [0.85138, 1.38718] |
| point-overlap-vec64 | 1.55383 [1.4644, 2.96817] | 1.08686 [0.609819, 1.24453] | 0.840393 [0.622296, 2.23295] / 0.153049 [0.106945, 0.270737] | 0.169208 [0.0722581, 1.67757] / 0.275293 [0.246036, 0.940553] |
| point-pair-inline4096-hot | 3.92943 [3.21272, 4.00399] | 0.374887 [0.360393, 0.450441] | 0.0448189 [0.0378151, 0.0497525] / 0.0308719 [0.0279754, 0.0360411] | 0.420904 [0.343202, 0.450853] / 0.0845855 [0.0720756, 0.105741] |
| point-pair-inline4096-disjoint | 1.0268 [1.01412, 1.05659] | 0.986873 [0.769758, 0.990329] | 1 [0.841667, 1.12676] / 1.14428 [1, 1.24224] | 1 [0.940273, 1.59778] / 1.053 [0.785145, 1.45529] |
| point-all256-scalar | 1.07027 [1.06986, 1.07185] | 1.13867 [1.12635, 1.14126] | 0.625288 [0.606601, 0.689462] / 0.523614 [0.349046, 0.612382] | 1.13132 [1.02575, 1.29392] / 0.753284 [0.2893, 0.975187] |
| churn-vec64-uniform | 1.76327 [1.50932, 2.46531] | 0.85806 [0.479064, 0.982873] | 0.958101 [0.703291, 1.27944] / 0.230088 [0.173445, 0.235893] | 0.783532 [0.660903, 0.800307] / 0.222153 [0.205039, 0.299604] |
| pair-scalar-hot-write | 2.71745 [2.59464, 3.211] | 0.597029 [0.50627, 0.631468] | unavailable / unavailable | 0.51497 [0.499371, 0.64857] / 0.490457 [0.468404, 0.554825] |
| durable-pair-1 | 0.879771 [0.737849, 1.00679] | 1.06326 [1.02731, 1.62358] | unavailable / unavailable | 0.644289 [0.514161, 1.53223] / unavailable |
| durable-pair-4 | 0.974314 [0.888767, 1.02548] | 1.01116 [0.915766, 1.21966] | unavailable / unavailable | 0.934492 [0.921539, 1.99952] / 0.938756 [0.797872, 2.04278] |
| durable-mixed50-8 | 0.663708 [0.648985, 1.09267] | 1.06692 [0.905847, 1.13576] | 1 [0.97, 1.03559] / 1.25797 [0.06005, 3917.91] | 1.05322 [0.84373, 1.52786] / 0.747322 [0.190489, 15.442] |

## Direct comparison with the P8 reverse-release control

These are candidate/reverse ratios measured on the same F8-based campaign. A candidate/F8 hotspot win does not replace comparison with this stronger existing control.

| Case | Throughput | Raw CPU/op | Read P99 / P99.9 | Write P99 / P99.9 |
| --- | ---: | ---: | ---: | ---: |
| ordinary-mixed50-1 | 1.05379 [0.795808, 1.52453] | 0.951106 [0.655941, 1.25683] | 1.01692 [0.89673, 1.33529] / 1.2391 [1.0885, 2.07248] | 1.06768 [0.95, 1.36038] / 1.56224 [1.30451, 3.07164] |
| ordinary-mixed20-8 | 0.739064 [0.6806, 0.874833] | 1.08991 [0.964157, 1.41059] | 0.78975 [0.754224, 1.05789] / 0.524155 [0.408236, 1.05433] | 0.836707 [0.771987, 1.03367] / 0.466713 [0.12113, 1.06586] |
| ordinary-mixed50-8 | 0.85105 [0.557352, 2.06606] | 1.15711 [0.500214, 1.26359] | 0.97264 [0.936609, 1.46065] / 0.699734 [0.678803, 2.88942] | 1.09986 [0.908163, 1.44374] / 0.632605 [0.437189, 6.71062] |
| ordinary-read-8 | 2.69945 [1.65375, 2.98724] | 0.68056 [0.482616, 0.716651] | 1.07209 [0.942939, 1.43659] / 1.07193 [0.895942, 1.43164] | unavailable / unavailable |
| keep-pair-vec64-hot | 0.105024 [0.102704, 0.139136] | 4.18437 [3.67498, 4.36787] | 6.11812 [6.00052, 7.53076] / 4.88287 [4.24735, 5.22057] | 6.07123 [5.98109, 7.38257] / 5.017 [4.30698, 5.11306] |
| point-pair-vec64-hot | 0.263463 [0.22249, 0.300696] | 2.13557 [1.67266, 2.20143] | 3.7331 [2.34063, 5.73061] / 3.233 [3.16662, 5.37133] | 6.1346 [4.52742, 9.74376] / 5.60154 [4.69587, 8.53306] |
| point-pair-vec64-shard | 0.209743 [0.144295, 0.232752] | 2.23104 [2.11782, 3.21215] | 2.64237 [2.46458, 3.56275] / 2.33581 [2.24136, 3.18056] | 4.73873 [4.27344, 6.18102] / 3.84872 [3.59147, 4.76749] |
| point-pair-vec64-uniform | 1.1324 [0.917329, 1.92814] | 0.911778 [0.65717, 1.41885] | 0.997067 [0.804404, 2.27424] / 0.889836 [0.864365, 14.2031] | 0.965577 [0.726209, 1.9844] / 0.993839 [0.843847, 13.2022] |
| point-pair-vec64-disjoint | 1.29001 [0.884179, 2.14721] | 0.968546 [0.747179, 0.992452] | 1.11111 [1, 1.11111] / 1.05263 [1.05236, 1.17544] | 1.04072 [0.87, 1.13636] / 1.15345 [1.1108, 1.28504] |
| point-overlap-vec64 | 1.8892 [0.999128, 3.56484] | 1.09343 [0.728742, 1.78295] | 1.27555 [1.05749, 3.04308] / 1.61091 [1.04929, 3.66805] | 0.274324 [0.114306, 1.30945] / 0.207789 [0.139829, 0.445791] |
| point-pair-inline4096-hot | 0.18186 [0.164735, 0.205298] | 2.77466 [2.35443, 3.08113] | 3.09163 [2.54617, 3.52383] / 2.43618 [2.26104, 3.43795] | 5.08653 [4.15662, 5.72515] / 3.81766 [3.66459, 5.52746] |
| point-pair-inline4096-disjoint | 1.0016 [0.582506, 1.62519] | 0.854678 [0.718309, 1.4425] | 1 [0.776923, 1.12676] / 1 [0.994475, 1.16959] | 1.00883 [0.948365, 1.40317] / 0.880763 [0.742844, 1.45644] |
| point-all256-scalar | 0.507399 [0.505938, 0.613134] | 2.10611 [2.09976, 2.12685] | 31.3185 [29.2892, 37.4399] / 15.0413 [14.8433, 21.6746] | 1.24854 [0.976826, 1.39586] / 1.20148 [0.668127, 1.22963] |
| churn-vec64-uniform | 0.987373 [0.458668, 1.0212] | 1.01781 [1.01597, 2.17375] | 1.23492 [1.18484, 2.46771] / 1.29981 [0.975857, 2.92042] | 1.19966 [1.15521, 2.19836] / 1.20587 [1.16482, 1.40919] |
| pair-scalar-hot-write | 0.0962705 [0.0684955, 0.104236] | 4.32601 [4.238, 6.46976] | unavailable / unavailable | 8.11822 [7.24965, 9.18727] / 6.61798 [6.59526, 6.86591] |

## All consistent adverse directions

Every item below retains all three same-repeat ratios. Raw CPU observations remain visible when unqualified and cannot establish CPU improvement or adoption.

- ordinary-mixed50-1 / read_p999_ns: 1.0475624, 1.1941748, 2.2652124
- ordinary-mixed50-1 / write_p999_ns: 1.3742479, 1.4453441, 1.4138412
- point-pair-inline4096-hot / write_p95_ns: 1.6463768, 1.4065352, 1.8172933
- point-all256-scalar / cpu_ns_op: 1.1412605, 1.1386693, 1.1263473
- point-all256-scalar / write_p95_ns: 1.2314505, 1.2959247, 1.1574052
- point-all256-scalar / write_p99_ns: 1.2939179, 1.0257457, 1.131323
- durable-pair-1 / cpu_ns_op: 1.6235811, 1.0632646, 1.0273111
- durable-mixed50-8 / write_p95_ns: 1.1455816, 1.0228802, 1.1443969

## Every observed adverse primary-metric comparison

A favorable median does not remove an adverse repeat. This table retains every candidate/F8 primary metric with at least one adverse observation; exact IDs and absolute observations are in JSON.

| Case / metric | Repeat 0 | Repeat 1 | Repeat 2 | Adverse / observed |
| --- | ---: | ---: | ---: | ---: |
| ordinary-mixed50-1 / cpu_ns_op | 1.2883497 | 0.7756044 | 1.0396614 | 2/3 |
| ordinary-mixed50-1 / throughput | 0.77636918 | 1.3003308 | 0.9617945 | 2/3 |
| ordinary-mixed50-1 / read_p95_ns | 1.193617 | 1.02079 | 0.82725528 | 2/3 |
| ordinary-mixed50-1 / read_p999_ns | 1.0475624 | 1.1941748 | 2.2652124 | 3/3 |
| ordinary-mixed50-1 / read_p99_ns | 1.172117 | 1.0362069 | 0.8389694 | 2/3 |
| ordinary-mixed50-1 / write_p95_ns | 1.2266112 | 1.0399202 | 0.83666062 | 2/3 |
| ordinary-mixed50-1 / write_p999_ns | 1.3742479 | 1.4453441 | 1.4138412 | 3/3 |
| ordinary-mixed50-1 / write_p99_ns | 1.2016667 | 1.0499168 | 0.88923557 | 2/3 |
| ordinary-mixed20-8 / cpu_ns_op | 0.59498331 | 0.58444223 | 1.2026807 | 1/3 |
| ordinary-mixed20-8 / throughput | 0.75338529 | 2.0153294 | 0.91548527 | 2/3 |
| ordinary-mixed20-8 / read_p95_ns | 0.81387479 | 0.8125 | 1.0713012 | 1/3 |
| ordinary-mixed20-8 / read_p999_ns | 0.61538462 | 0.40359578 | 1.2287507 | 1/3 |
| ordinary-mixed20-8 / read_p99_ns | 0.84528833 | 0.73174367 | 1.042796 | 1/3 |
| ordinary-mixed20-8 / write_p95_ns | 0.76819407 | 0.76539101 | 1.0440529 | 1/3 |
| ordinary-mixed20-8 / write_p999_ns | 0.78273322 | 0.35854643 | 1.1747866 | 1/3 |
| ordinary-mixed20-8 / write_p99_ns | 0.7891232 | 0.7635468 | 1.03367 | 1/3 |
| ordinary-mixed50-8 / read_p95_ns | 0.98307953 | 1.4022222 | 0.77057793 | 1/3 |
| ordinary-mixed50-8 / read_p999_ns | 1.0560852 | 1.9512987 | 0.62485137 | 2/3 |
| ordinary-mixed50-8 / read_p99_ns | 0.98613037 | 1.3327496 | 0.84308131 | 1/3 |
| ordinary-mixed50-8 / write_p95_ns | 0.94038748 | 1.3715342 | 0.85736926 | 1/3 |
| ordinary-mixed50-8 / write_p999_ns | 1.1241715 | 5.1218419 | 0.68641557 | 2/3 |
| ordinary-mixed50-8 / write_p99_ns | 0.94124559 | 1.2294197 | 0.96254682 | 1/3 |
| ordinary-read-8 / cpu_ns_op | 1.6336125 | 0.59697833 | 0.72908036 | 1/3 |
| ordinary-read-8 / throughput | 0.47413713 | 2.1709023 | 1.6183102 | 1/3 |
| ordinary-read-8 / read_p95_ns | 1.0323529 | 1.1154599 | 0.90338164 | 2/3 |
| ordinary-read-8 / read_p999_ns | 1.0338409 | 1.1933419 | 0.18811449 | 2/3 |
| ordinary-read-8 / read_p99_ns | 1.0244444 | 1.1309329 | 0.86745407 | 2/3 |
| point-pair-vec64-uniform / read_p95_ns | 1.0199601 | 0.92083333 | 1 | 1/3 |
| point-pair-vec64-uniform / read_p999_ns | 2.8024691 | 0.74416136 | 0.99253225 | 1/3 |
| point-pair-vec64-uniform / read_p99_ns | 1.0249688 | 0.96866097 | 0.96879875 | 1/3 |
| point-pair-vec64-uniform / write_p99_ns | 1.0241546 | 0.935 | 0.92914172 | 1/3 |
| point-pair-vec64-disjoint / cpu_ns_op | 0.85338749 | 1.024295 | 1.0759218 | 2/3 |
| point-pair-vec64-disjoint / throughput | 1.0785281 | 0.87198437 | 0.98231069 | 2/3 |
| point-pair-vec64-disjoint / read_p95_ns | 1.1267606 | 1.1267606 | 0.8875 | 2/3 |
| point-pair-vec64-disjoint / read_p999_ns | 1.005 | 0.85714286 | 1.1104972 | 2/3 |
| point-pair-vec64-disjoint / write_p95_ns | 1.052356 | 1.005 | 1 | 2/3 |
| point-pair-vec64-disjoint / write_p999_ns | 1.0226757 | 0.85138004 | 1.3871795 | 2/3 |
| point-pair-vec64-disjoint / write_p99_ns | 0.86206897 | 0.7641196 | 1.044 | 1/3 |
| point-overlap-vec64 / cpu_ns_op | 1.0868568 | 1.2445264 | 0.60981944 | 2/3 |
| point-overlap-vec64 / read_p95_ns | 2.916442 | 0.86935867 | 0.9334221 | 1/3 |
| point-overlap-vec64 / read_p99_ns | 2.2329451 | 0.62229617 | 0.84039334 | 1/3 |
| point-overlap-vec64 / write_p95_ns | 2.1443798 | 0.78141136 | 1.0072359 | 2/3 |
| point-overlap-vec64 / write_p99_ns | 1.6775674 | 0.072258109 | 0.16920777 | 1/3 |
| point-pair-inline4096-hot / write_p95_ns | 1.6463768 | 1.4065352 | 1.8172933 | 3/3 |
| point-pair-inline4096-disjoint / read_p999_ns | 1 | 1.1442786 | 1.242236 | 2/3 |
| point-pair-inline4096-disjoint / read_p99_ns | 1.1267606 | 0.84166667 | 1 | 1/3 |
| point-pair-inline4096-disjoint / write_p95_ns | 1.4475043 | 0.9532967 | 1.0083955 | 2/3 |
| point-pair-inline4096-disjoint / write_p999_ns | 1.0530012 | 0.78514515 | 1.4552929 | 2/3 |
| point-pair-inline4096-disjoint / write_p99_ns | 1.5977809 | 0.94027304 | 1 | 1/3 |
| point-all256-scalar / cpu_ns_op | 1.1412605 | 1.1386693 | 1.1263473 | 3/3 |
| point-all256-scalar / write_p95_ns | 1.2314505 | 1.2959247 | 1.1574052 | 3/3 |
| point-all256-scalar / write_p99_ns | 1.2939179 | 1.0257457 | 1.131323 | 3/3 |
| churn-vec64-uniform / read_p95_ns | 0.91902834 | 1.2 | 1.0723589 | 2/3 |
| churn-vec64-uniform / read_p99_ns | 0.70329057 | 1.2794411 | 0.95810056 | 1/3 |
| churn-vec64-uniform / write_p95_ns | 0.86231884 | 1.1727447 | 1.0534759 | 2/3 |
| durable-pair-1 / cpu_ns_op | 1.6235811 | 1.0632646 | 1.0273111 | 3/3 |
| durable-pair-1 / throughput | 0.73784925 | 1.0067851 | 0.87977078 | 2/3 |
| durable-pair-1 / write_p95_ns | 0.83495295 | 0.88582913 | 1.1559154 | 1/3 |
| durable-pair-1 / write_p99_ns | 0.64428879 | 0.51416128 | 1.5322286 | 1/3 |
| durable-pair-4 / cpu_ns_op | 1.0111636 | 1.2196606 | 0.91576607 | 2/3 |
| durable-pair-4 / throughput | 0.97431433 | 0.88876733 | 1.0254835 | 2/3 |
| durable-pair-4 / write_p95_ns | 1.0139122 | 0.88998586 | 1.2182766 | 2/3 |
| durable-pair-4 / write_p999_ns | 0.79787237 | 0.93875642 | 2.042776 | 1/3 |
| durable-pair-4 / write_p99_ns | 0.93449198 | 0.9215394 | 1.9995175 | 1/3 |
| durable-mixed50-8 / cpu_ns_op | 1.0669185 | 1.1357645 | 0.90584688 | 2/3 |
| durable-mixed50-8 / throughput | 0.6489846 | 0.66370832 | 1.0926712 | 2/3 |
| durable-mixed50-8 / read_p95_ns | 0.99447514 | 1.0052632 | 0.99447514 | 1/3 |
| durable-mixed50-8 / read_p999_ns | 0.060049958 | 1.2579657 | 3917.9058 | 2/3 |
| durable-mixed50-8 / read_p99_ns | 1 | 0.97 | 1.0355872 | 1/3 |
| durable-mixed50-8 / write_p95_ns | 1.1455816 | 1.0228802 | 1.1443969 | 3/3 |
| durable-mixed50-8 / write_p999_ns | 0.1904893 | 0.74732212 | 15.442012 | 1/3 |
| durable-mixed50-8 / write_p99_ns | 1.0532205 | 0.84373 | 1.527864 | 2/3 |

## Qualification and scope

Ratios are calculated within each repeat before their median/range. No median products, pooled percentiles, timer subtraction, deleted slow runs or invented missing receipts are used. P99.9 requires 100,000 samples separately for each role. Durable one-worker P99.9 is unavailable.

Normal phase CPU includes coordination/recording/worker-exit work; final lifetime costs are separate. Normal and durable process CPU-before probes precede wall begin, and CPU-after probes follow wall end: process CPU therefore has a wider bracket than throughput wall. Their endpoint difference is not measured; the declared CPU/wall capacity inequality remains a numerical sanity gate, not an exact same-window attribution. Worker CPU probes are enclosed by their reported worker wall intervals. Point/Keep/two-key/256-key contracts remain distinct. Durable RandomState routing varies between processes; clean reopen is not a crash/power-loss proof. These fixed-batch closed-loop results do not reproduce U's fixed-arrival experiment or certify a production SLO.

The byte point-read/write source path is unchanged. Variation in those independent ordinary controls cannot by itself be credited to the transaction admission algorithm. Passing CPU window arithmetic does not prove physical exclusivity or remove compiler/layout/scheduler confounding.

Missing receipts: []

Attempted without completion: []

Observed failures: []

CPU rejected: []

Root summary check: {'status': 'matching', 'rows': 330, 'coverage_same_as_audit': True, 'differences': []}

Rendered tables and CSV check: {'status': 'matching', 'markdown_rows': 107, 'markdown_numeric_cells': 428, 'csv_rows': 330, 'differences': []}

Errors: []
