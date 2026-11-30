# Independent P9 numerical review

Observed complete records: **221/330**; validated timed public calls: **134,760,000**; strict CPU qualified: **221/221**.

Campaign complete: **False**. Artifact/arithmetic valid: **True**. An attempted receipt is in progress or has unreported completion; it is not relabeled an observed failure.

This independent reader executes no benchmark and imports no producer summarizer. It verifies frozen current/Git inputs, original ELFs where available, lossless raw archives, exact role counts, cumulative-bin nearest-rank quantiles, the predeclared raw CPU invariants and direct matched-repeat ratios.

| Case | Throughput candidate/F8 | Raw CPU/op candidate/F8 | Read P99 / P99.9 | Write P99 / P99.9 |
| --- | ---: | ---: | ---: | ---: |
| ordinary-mixed50-1 | 1.03835 [0.776369, 1.30033] (partial n=2) | 1.03198 [0.775604, 1.28835] (partial n=2) | 1.10416 [1.03621, 1.17212] (partial n=2) / 1.12087 [1.04756, 1.19417] (partial n=2) | 1.12579 [1.04992, 1.20167] (partial n=2) / 1.4098 [1.37425, 1.44534] (partial n=2) |
| ordinary-mixed20-8 | 1.38436 [0.753385, 2.01533] (partial n=2) | 0.589713 [0.584442, 0.594983] (partial n=2) | 0.788516 [0.731744, 0.845288] (partial n=2) / 0.50949 [0.403596, 0.615385] (partial n=2) | 0.776335 [0.763547, 0.789123] (partial n=2) / 0.57064 [0.358546, 0.782733] (partial n=2) |
| ordinary-mixed50-8 | 1.20688 [1.12883, 1.28494] (partial n=2) | 0.826971 [0.819383, 0.83456] (partial n=2) | 1.15944 [0.98613, 1.33275] (partial n=2) / 1.50369 [1.05609, 1.9513] (partial n=2) | 1.08533 [0.941246, 1.22942] (partial n=2) / 3.12301 [1.12417, 5.12184] (partial n=2) |
| ordinary-read-8 | 1.32252 [0.474137, 2.1709] (partial n=2) | 1.1153 [0.596978, 1.63361] (partial n=2) | 1.07769 [1.02444, 1.13093] (partial n=2) / 1.11359 [1.03384, 1.19334] (partial n=2) | unavailable / unavailable |
| keep-pair-vec64-hot | 2.9426 [2.32855, 3.55664] (partial n=2) | 0.58002 [0.45676, 0.703279] (partial n=2) | 0.654363 [0.645835, 0.662891] (partial n=2) / 0.540925 [0.526027, 0.555824] (partial n=2) | 0.64931 [0.6342, 0.664419] (partial n=2) / 0.53245 [0.5253, 0.5396] (partial n=2) |
| point-pair-vec64-hot | 17.9503 [17.7734, 18.1272] (partial n=2) | 0.108805 [0.107314, 0.110296] (partial n=2) | 0.0241922 [0.0188698, 0.0295145] (partial n=2) / 0.023167 [0.0225161, 0.0238179] (partial n=2) | 0.195813 [0.155737, 0.235889] (partial n=2) / 0.0667417 [0.0587739, 0.0747096] (partial n=2) |
| point-pair-vec64-shard | 9.6781 [7.60682, 11.7494] (partial n=2) | 0.186531 [0.151059, 0.222003] (partial n=2) | 0.017969 [0.0148163, 0.0211217] (partial n=2) / 0.0149762 [0.0134654, 0.0164871] (partial n=2) | 0.143301 [0.132352, 0.154249] (partial n=2) / 0.0449024 [0.0389725, 0.0508322] (partial n=2) |
| point-pair-vec64-uniform | 1.9564 [1.69891, 2.21388] (partial n=2) | 0.66323 [0.531175, 0.795285] (partial n=2) | 0.996815 [0.968661, 1.02497] (partial n=2) / 1.77332 [0.744161, 2.80247] (partial n=2) | 0.979577 [0.935, 1.02415] (partial n=2) / 0.686204 [0.555441, 0.816967] (partial n=2) |
| point-pair-vec64-disjoint | 0.975256 [0.871984, 1.07853] (partial n=2) | 0.938841 [0.853387, 1.0243] (partial n=2) | 0.994505 [0.989011, 1] (partial n=2) / 0.931071 [0.857143, 1.005] (partial n=2) | 0.813094 [0.76412, 0.862069] (partial n=2) / 0.937028 [0.85138, 1.02268] (partial n=2) |
| point-overlap-vec64 | 1.50911 [1.4644, 1.55383] (partial n=2) | 1.16569 [1.08686, 1.24453] (partial n=2) | 1.42762 [0.622296, 2.23295] (partial n=2) / 0.188841 [0.106945, 0.270737] (partial n=2) | 0.874913 [0.0722581, 1.67757] (partial n=2) / 0.593295 [0.246036, 0.940553] (partial n=2) |
| point-pair-inline4096-hot | 3.96671 [3.92943, 4.00399] (partial n=2) | 0.36764 [0.360393, 0.374887] (partial n=2) | 0.041317 [0.0378151, 0.0448189] (partial n=2) / 0.0294237 [0.0279754, 0.0308719] (partial n=2) | 0.382053 [0.343202, 0.420904] (partial n=2) / 0.0783306 [0.0720756, 0.0845855] (partial n=2) |
| point-pair-inline4096-disjoint | 1.02046 [1.01412, 1.0268] (partial n=2) | 0.880043 [0.769758, 0.990329] (partial n=2) | 0.984214 [0.841667, 1.12676] (partial n=2) / 1.07214 [1, 1.14428] (partial n=2) | 1.26903 [0.940273, 1.59778] (partial n=2) / 0.919073 [0.785145, 1.053] (partial n=2) |
| point-all256-scalar | 1.07106 [1.07027, 1.07185] (partial n=2) | 1.13996 [1.13867, 1.14126] (partial n=2) | 0.648031 [0.606601, 0.689462] (partial n=2) / 0.480714 [0.349046, 0.612382] (partial n=2) | 1.15983 [1.02575, 1.29392] (partial n=2) / 0.632244 [0.2893, 0.975187] (partial n=2) |
| churn-vec64-uniform | 1.63629 [1.50932, 1.76327] (partial n=2) | 0.920467 [0.85806, 0.982873] (partial n=2) | 0.991366 [0.703291, 1.27944] (partial n=2) / 0.201766 [0.173445, 0.230088] (partial n=2) | 0.730605 [0.660903, 0.800307] (partial n=2) / 0.213596 [0.205039, 0.222153] (partial n=2) |
| pair-scalar-hot-write | 2.96423 [2.71745, 3.211] (partial n=2) | 0.551649 [0.50627, 0.597029] (partial n=2) | unavailable / unavailable | 0.573971 [0.499371, 0.64857] (partial n=2) / 0.47943 [0.468404, 0.490457] (partial n=2) |
| durable-pair-1 | unavailable | unavailable | unavailable / unavailable | unavailable / unavailable |
| durable-pair-4 | unavailable | unavailable | unavailable / unavailable | unavailable / unavailable |
| durable-mixed50-8 | unavailable | unavailable | unavailable / unavailable | unavailable / unavailable |

## All consistent adverse directions

Every item below retains all three same-repeat ratios. Raw CPU observations remain visible when unqualified and cannot establish CPU improvement or adoption.

- No complete three-pair adverse direction is available in this snapshot; this is not evidence of universal improvement.

## Qualification and scope

Ratios are calculated within each repeat before their median/range. No median products, pooled percentiles, timer subtraction, deleted slow runs or invented missing receipts are used. P99.9 requires 100,000 samples separately for each role. Durable one-worker P99.9 is unavailable.

Normal phase CPU includes coordination/recording/worker-exit work; final lifetime costs are separate. Point/Keep/two-key/256-key contracts remain distinct. Durable RandomState routing varies between processes; clean reopen is not a crash/power-loss proof. These fixed-batch closed-loop results do not reproduce U's fixed-arrival experiment or certify a production SLO.

Missing receipts: ['221', '222', '223', '224', '225', '226', '227', '228', '229', '230', '231', '232', '233', '234', '235', '236', '237', '238', '239', '240', '241', '242', '243', '244', '245', '246', '247', '248', '249', '250', '251', '252', '253', '254', '255', '256', '257', '258', '259', '260', '261', '262', '263', '264', '265', '266', '267', '268', '269', '270', '271', '272', '273', '274', '275', '276', '277', '278', '279', '280', '281', '282', '283', '284', '285', '286', '287', '288', '289', '290', '291', '292', '293', '294', '295', '296', '297', '298', '299', '300', '301', '302', '303', '304', '305', '306', '307', '308', '309', '310', '311', '312', '313', '314', '315', '316', '317', '318', '319', '320', '321', '322', '323', '324', '325', '326', '327', '328', '329']

Attempted without completion: []

Observed failures: []

CPU rejected: []

Root summary check: {'status': 'matching', 'rows': 11, 'coverage_same_as_audit': False, 'differences': []}

Errors: []
