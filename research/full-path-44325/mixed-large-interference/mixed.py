import json, os, pathlib, subprocess, sys
here = pathlib.Path(__file__).resolve().parent
n = int(sys.argv[1])
arms = sys.argv[2:] or ['base', 'base']
for i in range(6):
    for slow_period in (0, 20_000_000, 5_000_000, 1_250_000):
        for choice in ((0, 1) if i % 2 == 0 else (1, 0)):
            proc = subprocess.Popen(['taskset','-c','0',str(here/arms[choice]),'127.0.0.1:0','2'],
                                    stdout=subprocess.PIPE, text=True)
            try:
                endpoint = proc.stdout.readline().strip()
                assert endpoint.startswith('127.0.0.1:'), endpoint
                stat = pathlib.Path('/proc', str(proc.pid), 'stat')
                def cpu():
                    fields = stat.read_text().rsplit(')', 1)[1].split()
                    return sum(int(fields[i]) for i in (11, 12))
                initial = cpu()
                raw = subprocess.check_output([str(here/'mixed'),endpoint.rsplit(':',1)[1],str(n),
                    '25000',str(slow_period),'524288'], timeout=75)
                assert len(list(stat.parent.joinpath('task').iterdir())) == 1
                print(json.dumps(dict(round=i, arm=choice, binary=arms[choice], bulk_period_ns=slow_period,
                    clock_ticks=os.sysconf('SC_CLK_TCK'), server_cpu_ticks=cpu()-initial,
                    **json.loads(raw))), flush=True)
            finally:
                proc.terminate()
                proc.wait(timeout=5)
