# Retained Lua product first-use control

Six balanced rounds, eight fresh processes per arm per round. Complete loopback calls; no inferred P99 from sparse first calls. Warm64 full calls recorded. Startup begins before taskset/Popen and is ready after first PING; through-first includes all startup and first EVAL. Server CPU includes taskset/startup. Not a replacement for steady-state TCP/API panels; no cross-host pooling or AA subtraction.

| Comparison | Metric | Paired change | Paired delta ns | Adverse rounds |
|---|---|---:|---:|---:|
| aa self/parent | ready_wall_ns | -0.88% | -29079.5 | 2/6 |
| aa self/parent | ready_server_cpu_ns | -0.29% | -9270.2 | 2/6 |
| aa self/parent | first_eval_wall_ns | -0.54% | -5983.5 | 3/6 |
| aa self/parent | first_eval_cpu_ns | +9.63% | +63366.0 | 3/6 |
| aa self/parent | through_first_wall_ns | -0.86% | -38366.5 | 2/6 |
| aa self/parent | through_first_cpu_ns | -0.75% | -31809.5 | 2/6 |
| aa self/parent | second_eval_wall_ns | -0.73% | -3634.0 | 1/6 |
| aa self/parent | warm_eval_mean_wall_ns | +0.16% | +722.4 | 4/6 |
| aa self/parent | warm_eval_mean_cpu_ns | +0.13% | +615.3 | 5/6 |
| aa self/parent | first_mutation_wall_ns | +0.10% | +4262.8 | 4/6 |
| ab thread_only/parent | ready_wall_ns | +0.33% | +10905.8 | 4/6 |
| ab thread_only/parent | ready_server_cpu_ns | -2.24% | -71746.2 | 1/6 |
| ab thread_only/parent | first_eval_wall_ns | +9.60% | +110812.2 | 6/6 |
| ab thread_only/parent | first_eval_cpu_ns | +45.87% | +292699.5 | 5/6 |
| ab thread_only/parent | through_first_wall_ns | +2.37% | +106135.8 | 6/6 |
| ab thread_only/parent | through_first_cpu_ns | +1.58% | +67218.5 | 5/6 |
| ab thread_only/parent | second_eval_wall_ns | -2.33% | -11802.0 | 2/6 |
| ab thread_only/parent | warm_eval_mean_wall_ns | -0.36% | -1672.6 | 1/6 |
| ab thread_only/parent | warm_eval_mean_cpu_ns | -0.16% | -768.9 | 2/6 |
| ab thread_only/parent | first_mutation_wall_ns | +0.15% | +6805.2 | 4/6 |
| ab candidate/parent | ready_wall_ns | -0.84% | -28357.8 | 2/6 |
| ab candidate/parent | ready_server_cpu_ns | -3.87% | -123957.0 | 1/6 |
| ab candidate/parent | first_eval_wall_ns | +9.17% | +105203.8 | 6/6 |
| ab candidate/parent | first_eval_cpu_ns | +38.73% | +258011.8 | 5/6 |
| ab candidate/parent | through_first_wall_ns | +2.18% | +97620.0 | 6/6 |
| ab candidate/parent | through_first_cpu_ns | +2.55% | +106961.2 | 4/6 |
| ab candidate/parent | second_eval_wall_ns | -2.88% | -14727.5 | 0/6 |
| ab candidate/parent | warm_eval_mean_wall_ns | +0.11% | +510.7 | 4/6 |
| ab candidate/parent | warm_eval_mean_cpu_ns | +0.18% | +827.2 | 4/6 |
| ab candidate/parent | first_mutation_wall_ns | +0.52% | +22817.5 | 4/6 |
| ab candidate/thread_only | ready_wall_ns | -0.41% | -13718.2 | 2/6 |
| ab candidate/thread_only | ready_server_cpu_ns | -1.22% | -38238.0 | 2/6 |
| ab candidate/thread_only | first_eval_wall_ns | -0.21% | -2621.8 | 1/6 |
| ab candidate/thread_only | first_eval_cpu_ns | -1.51% | -14985.5 | 3/6 |
| ab candidate/thread_only | through_first_wall_ns | -0.60% | -27611.5 | 2/6 |
| ab candidate/thread_only | through_first_cpu_ns | -1.13% | -49073.2 | 2/6 |
| ab candidate/thread_only | second_eval_wall_ns | -0.92% | -4578.5 | 2/6 |
| ab candidate/thread_only | warm_eval_mean_wall_ns | +0.55% | +2529.6 | 5/6 |
| ab candidate/thread_only | warm_eval_mean_cpu_ns | +0.35% | +1654.7 | 6/6 |
| ab candidate/thread_only | first_mutation_wall_ns | -0.09% | -4115.5 | 3/6 |
