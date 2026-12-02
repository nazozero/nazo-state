#!/usr/bin/env python3
from pathlib import Path

p = Path("src/store.rs")
text = p.read_text()
anchor = "                .collect();\n            shard.1.store("
assert text.count(anchor) == 1
p.write_text(text.replace(anchor, "                .map(|Record { key, value, .. }| (key, value))\n" + anchor))
