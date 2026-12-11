# Independent audit correction

The first independent reader incorrectly required each concurrent lane active duration to be at least five seconds. The frozen protocol has a shared five-second deadline: a lane starts slightly after shared start and can legitimately have active duration just below five seconds while finishing after the shared deadline. The first reader rejected AA cell5 ordinary lane with active4.999967424s, start170075ns, finish5000137557ns, shared5000238534ns,11836verifiedcommands. All22AA and19AB below-five-active lane records finish after the shared five-second deadline.

The correction checks positive lane active duration and actual finish_since_shared_start_ns >=5000000000, retaining the existing shared elapsed >=5000000000, >=1000per-lane sample and independent clock/histogram constraints. No experiment, threshold, row, raw output or original runner changed. The original script, first3975613-check rejection and raw output remain saved.
