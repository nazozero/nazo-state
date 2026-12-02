# Absolute medians, separate measurement processes

Base = 1be418ac; candidate = e7a47216 runtime. CPU is whole-process work CPU/op.
Final barriers/checkpoints are included in throughput and CPU; latency samples are API calls.
P99.9 NA if <100000 samples per process. Full values, maintenance and recovery: TABLES.csv.

|Case|Variant|op/s|CPU ns/op|RSS MiB|PSS MiB|P95 us|P99 us|P99.9 us|
|---|---|---:|---:|---:|---:|---:|---:|---:|
|memory/mixed20/64B/t1/throughput/n1048576/cpFalse|baseline|42,647,011|23|2.666|0.873|NA|NA|NA|
|memory/mixed20/64B/t1/throughput/n1048576/cpFalse|candidate|42,584,092|23|2.680|0.885|NA|NA|NA|
|memory/mixed20/64B/t4/throughput/n1048576/cpFalse|baseline|27,926,294|126|2.725|0.932|NA|NA|NA|
|memory/mixed20/64B/t4/throughput/n1048576/cpFalse|candidate|46,529,053|51|2.691|0.910|NA|NA|NA|
|memory/mixed20/4096B/t1/throughput/n1048576/cpFalse|baseline|18,782,146|53|10.795|8.964|NA|NA|NA|
|memory/mixed20/4096B/t1/throughput/n1048576/cpFalse|candidate|19,105,654|52|10.795|8.969|NA|NA|NA|
|memory/mixed20/4096B/t4/throughput/n1048576/cpFalse|baseline|12,247,364|268|11.314|9.463|NA|NA|NA|
|memory/mixed20/4096B/t4/throughput/n1048576/cpFalse|candidate|12,224,001|270|11.389|9.590|NA|NA|NA|
|write/write/64B/t1/alloc/n4096/cpFalse|baseline|533,162|1,406|2.639|0.867|NA|NA|NA|
|write/write/64B/t1/alloc/n4096/cpFalse|candidate|709,109|968|2.717|0.864|NA|NA|NA|
|write/write/64B/t4/alloc/n4096/cpFalse|baseline|303,331|6,740|2.748|0.920|NA|NA|NA|
|write/write/64B/t4/alloc/n4096/cpFalse|candidate|305,394|6,691|2.766|0.935|NA|NA|NA|
|write/write/4096B/t1/alloc/n4096/cpFalse|baseline|145,172|5,417|10.756|8.903|NA|NA|NA|
|write/write/4096B/t1/alloc/n4096/cpFalse|candidate|158,172|5,064|10.691|8.914|NA|NA|NA|
|write/write/4096B/t4/alloc/n4096/cpFalse|baseline|134,813|6,755|16.137|14.312|NA|NA|NA|
|write/write/4096B/t4/alloc/n4096/cpFalse|candidate|134,825|10,303|14.453|12.620|NA|NA|NA|
|sync/write/64B/t1/alloc/n4096/cpFalse|baseline|815|28,871|2.691|0.875|NA|NA|NA|
|sync/write/64B/t1/alloc/n4096/cpFalse|candidate|813|28,616|2.662|0.876|NA|NA|NA|
|sync/write/64B/t4/alloc/n4096/cpFalse|baseline|1,835|21,484|2.744|0.927|NA|NA|NA|
|sync/write/64B/t4/alloc/n4096/cpFalse|candidate|1,851|21,578|2.736|0.966|NA|NA|NA|
|sync/write/4096B/t1/alloc/n4096/cpFalse|baseline|750|34,032|10.734|8.912|NA|NA|NA|
|sync/write/4096B/t1/alloc/n4096/cpFalse|candidate|717|34,438|10.756|8.899|NA|NA|NA|
|sync/write/4096B/t4/alloc/n4096/cpFalse|baseline|1,641|30,881|11.176|9.411|NA|NA|NA|
|sync/write/4096B/t4/alloc/n4096/cpFalse|candidate|1,429|37,012|11.100|9.287|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n16384/cpTrue|baseline|222,049|3,660|15.926|14.140|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n16384/cpTrue|candidate|223,609|4,400|15.664|13.785|NA|NA|NA|
|sync/mixed20/4096B/t4/throughput/n16384/cpTrue|baseline|7,187|9,206|14.807|13.027|NA|NA|NA|
|sync/mixed20/4096B/t4/throughput/n16384/cpTrue|candidate|6,979|9,050|14.955|13.098|NA|NA|NA|
|memory/mixed20/64B/t4/throughput/n1048576/cpFalse|baseline|55,498,592|72|2.729|0.923|NA|NA|NA|
|memory/mixed20/64B/t4/throughput/n1048576/cpFalse|candidate|55,365,215|72|2.768|0.925|NA|NA|NA|
|memory/mixed20/4096B/t4/throughput/n1048576/cpFalse|baseline|25,597,422|149|12.533|10.753|NA|NA|NA|
|memory/mixed20/4096B/t4/throughput/n1048576/cpFalse|candidate|25,644,837|150|12.238|10.408|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n16384/cpTrue|baseline|220,025|3,892|14.918|13.072|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n16384/cpTrue|candidate|238,153|3,747|14.879|13.077|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n262144/cpTrue|baseline|720,102|2,710|16.176|14.350|NA|NA|NA|
|write/mixed20/4096B/t4/throughput/n262144/cpTrue|candidate|782,506|2,611|16.332|14.542|NA|NA|NA|
|sync/write/64B/t1/throughput/n4096/cpFalse|baseline|664|28,726|2.699|0.872|NA|NA|NA|
|sync/write/64B/t1/throughput/n4096/cpFalse|candidate|650|28,296|2.686|0.870|NA|NA|NA|
|sync/write/64B/t1/latency/n4096/cpFalse|baseline|631|28,969|2.764|0.935|2,834.470|4,163.391|NA|
|sync/write/64B/t1/latency/n4096/cpFalse|candidate|645|28,738|2.756|0.933|2,844.621|4,684.911|NA|
|sync/write/64B/t4/throughput/n4096/cpFalse|baseline|1,479|24,539|2.752|0.944|NA|NA|NA|
|sync/write/64B/t4/throughput/n4096/cpFalse|candidate|1,470|23,961|2.773|0.937|NA|NA|NA|
|sync/write/64B/t4/latency/n4096/cpFalse|baseline|1,526|25,189|2.873|1.015|4,315.967|6,737.857|NA|
|sync/write/64B/t4/latency/n4096/cpFalse|candidate|1,391|25,481|2.832|1.004|4,977.600|7,919.765|NA|
|sync/write/4096B/t1/throughput/n4096/cpFalse|baseline|593|35,469|10.754|8.913|NA|NA|NA|
|sync/write/4096B/t1/throughput/n4096/cpFalse|candidate|570|35,304|10.719|8.911|NA|NA|NA|
|sync/write/4096B/t1/latency/n4096/cpFalse|baseline|574|35,307|10.773|8.938|3,323.816|5,493.096|NA|
|sync/write/4096B/t1/latency/n4096/cpFalse|candidate|580|34,892|10.797|8.937|3,361.311|5,619.033|NA|
|sync/write/4096B/t4/throughput/n4096/cpFalse|baseline|1,217|36,090|11.041|9.247|NA|NA|NA|
|sync/write/4096B/t4/throughput/n4096/cpFalse|candidate|1,212|36,039|10.990|9.173|NA|NA|NA|
|sync/write/4096B/t4/latency/n4096/cpFalse|baseline|1,240|36,323|11.006|9.202|5,534.645|8,139.931|NA|
|sync/write/4096B/t4/latency/n4096/cpFalse|candidate|1,233|35,712|11.062|9.280|5,599.989|8,562.512|NA|
|write/write/64B/t1/throughput/n131072/cpFalse|baseline|726,343|1,335|2.691|0.869|NA|NA|NA|
|write/write/64B/t1/throughput/n131072/cpFalse|candidate|1,047,383|897|2.688|0.875|NA|NA|NA|
|write/write/64B/t1/latency/n131072/cpFalse|baseline|703,814|1,384|3.686|1.873|1.870|2.265|8.845|
|write/write/64B/t1/latency/n131072/cpFalse|candidate|988,831|956|3.672|1.851|1.240|1.774|7.580|
|write/write/64B/t4/throughput/n131072/cpFalse|baseline|402,682|5,263|2.789|0.936|NA|NA|NA|
|write/write/64B/t4/throughput/n131072/cpFalse|candidate|528,583|4,538|2.781|0.933|NA|NA|NA|
|write/write/64B/t4/latency/n131072/cpFalse|baseline|390,042|5,539|3.752|1.960|14.190|19.415|27.199|
|write/write/64B/t4/latency/n131072/cpFalse|candidate|512,628|4,744|3.717|1.937|11.264|15.960|23.075|
|write/write/4096B/t1/throughput/n131072/cpFalse|baseline|186,692|4,918|10.816|8.973|NA|NA|NA|
|write/write/4096B/t1/throughput/n131072/cpFalse|candidate|198,552|4,597|10.756|8.972|NA|NA|NA|
|write/write/4096B/t1/latency/n131072/cpFalse|baseline|181,413|5,083|11.762|9.981|5.755|15.835|20.334|
|write/write/4096B/t1/latency/n131072/cpFalse|candidate|191,664|4,748|11.830|9.973|5.485|15.280|19.910|
|write/write/4096B/t4/throughput/n131072/cpFalse|baseline|181,084|11,925|12.412|10.576|NA|NA|NA|
|write/write/4096B/t4/throughput/n131072/cpFalse|candidate|208,542|11,438|12.465|10.722|NA|NA|NA|
|write/write/4096B/t4/latency/n131072/cpFalse|baseline|180,407|11,768|13.598|11.779|29.445|34.255|49.949|
|write/write/4096B/t4/latency/n131072/cpFalse|candidate|209,065|11,571|13.207|11.355|26.829|32.584|49.994|
