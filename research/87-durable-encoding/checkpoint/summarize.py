import json
from pathlib import Path
import statistics
import sys

print("case\tcodec\tV1_B\texport_B\tprev_in_window\tall_repeats\tmax_distance_B\tenc_us\tdec_us\texport_cpu_us\trestore_cpu_us\texport_wall_us\trestore_wall_us\topen_cpu_us\texport_HWM_KiB\trestore_HWM_KiB")
for line in Path(sys.argv[1]).read_text().splitlines():
    row = json.loads(line)
    trials = row["trials"]
    def us(op, name):
        return round(statistics.median(t[op][name] for t in trials) / 1000)
    def rss(op):
        return max(t[op]["VmHWM_KiB"] for t in trials)
    order = row["order"]
    print(*[row["case"], row["algorithm"], trials[0]["export"]["input_bytes"],
            trials[0]["export"]["output_bytes"], order["nearest_repeat_within_65535"],
            order["nearest_repeat_count"], order["nearest_repeat_max_B"] or 0,
            us("export", "codec_cpu_ns"), us("restore", "codec_cpu_ns"),
            us("export", "cpu_ns"), us("restore", "cpu_ns"),
            us("export", "wall_ns"), us("restore", "wall_ns"),
            round(statistics.median(t["open_cpu_ns"] for t in trials)/1000),
            rss("export"), rss("restore")], sep="\t")
