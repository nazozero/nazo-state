"""Add the early-return method beside the original in a disposable acceptance build."""
import hashlib
from pathlib import Path
import sys

stock, direct = (Path(p).read_bytes() for p in sys.argv[1:3])
assert hashlib.sha256(stock).hexdigest() == "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053"
assert hashlib.sha256(direct).hexdigest() == "33407ab403350c61c2966557e805e30e1efc2e8893ce96de837c1d9894ad110e"
start = b"    #[inline]\n    pub fn remove<Q>"
next_method = b"    #[inline]\n    pub(crate) fn mutate"
direct_method = direct[direct.index(start):direct.index(next_method)]
assert direct_method.count(b"pub fn remove<Q>") == 1
extra = direct_method.replace(b"pub fn remove<Q>", b"pub fn remove_direct<Q>")
assert stock.count(next_method) == 1
Path(sys.argv[3]).write_bytes(stock.replace(next_method, extra + next_method))
