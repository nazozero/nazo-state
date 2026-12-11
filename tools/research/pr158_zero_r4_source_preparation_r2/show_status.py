#!/usr/bin/env python3
import json
import sys
from pathlib import Path
root = Path(sys.argv[1])
status = root.with_name(root.name + ".preparation.json")
if status.is_file():
    value = json.loads(status.read_bytes())
    print("PREPARATION_SUMMARY " + json.dumps({k:value.get(k) for k in ("complete","stage","error","product_runs","cargo_runs","benchmark_runs","source_receipt","source_pins","publication","publication_entries","cell_counts")}, sort_keys=True))
else:
    print("PREPARATION_STATUS_NOT_CREATED")
