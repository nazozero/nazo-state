"""Emit independent deterministic SHAKE256 fixture bytes; codecs never read this seed."""
import hashlib
import sys

seed = b"nazo-state E 21303 codec comparison v1, independent byte stream"
with open(sys.argv[1], "wb") as out:
    out.write(hashlib.shake_256(seed).digest(12 * 1024 * 1024))
