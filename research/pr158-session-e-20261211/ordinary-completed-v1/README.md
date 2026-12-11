# Session E ordinary study evidence

Read [REPORT.md](REPORT.md) for the complete outcome, negative results, scope and exact source identities.

The study is closed at union A/A failure: 144 of 192 planned windows, no union A/B and no retry.

Run the portable verifier with Python 3.11 or newer:

```sh
python3 review/verify.py
```

All 510 original non-ELF member bytes are preserved. Nine ELF bodies and the original ZIP container are explicitly excluded; all 519 member hashes, sizes and the prior complete streamed ELF audit are retained. See [manifest.json](manifest.json) and the report before interpreting the results.
