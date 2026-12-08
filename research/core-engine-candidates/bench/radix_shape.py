"""Linux radix geometry experiment. Pass an available CPU number. Emits per-run CSV."""
import csv
import pathlib
import random
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
SHAPES = {"r4": (2, 24), "r8": (3, 24), "r16": (4, 24), "l12": (3, 12), "l48": (3, 48)}
source = (HERE.parent / "src/index.rs").read_text()
writer = csv.writer(sys.stdout, lineterminator="\n")
writer.writerow("round shape n value_bytes status insert_ns_per_op get_ns_per_op pinned_put_ns_per_op live_pss_above_empty_kib pinned_pss_delta_kib capture_ns last_snapshot_drop_us".split())

with tempfile.TemporaryDirectory() as folder:
    root = pathlib.Path(folder)
    driver = root / "driver.rs"
    driver.write_bytes((HERE / "radix_shape.rs").read_bytes())
    for name, (bits, leaf_limit) in SHAPES.items():
        code = source.replace("STRIDE: u32 = 3", f"STRIDE: u32 = {bits}")
        code = code.replace("LEAF_LIMIT: usize = 24", f"LEAF_LIMIT: usize = {leaf_limit}")
        if bits == 4:
            code = code.replace("mask: u8", "mask: u16").replace("bit: u8", "bit: u16")
        (root / "impl.rs").write_text(code)
        subprocess.run(["rustc", "--edition", "2024", "-O", driver, "-o", root / name], check=True)
    for run in range(3):
        order = ["r8", "r4", "r16", "l12", "l48"]
        random.Random(run).shuffle(order)
        for n, value_bytes in [(131072, 8), (1048576, 8), (131072, 240)]:
            for name in order:
                proc = subprocess.run(
                    ["taskset", "-c", sys.argv[1], root / name, str(n), str(value_bytes)],
                    stdout=subprocess.PIPE, text=True,
                )
                if proc.returncode == 0:
                    writer.writerow([run, name, n, value_bytes, "ok"] + proc.stdout.strip().split(",")[2:])
                else:
                    writer.writerow([run, name, n, value_bytes, f"exit_{proc.returncode}"] + [""] * 7)
                sys.stdout.flush()
