"""Select the exact core integration test used by a Linux fault driver."""
from pathlib import Path
import subprocess
import sys

if not __debug__:
    raise SystemExit("Acceptance checks require Python assertions. Disable optimization.")


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "capabilities"))
import run_capability_ci as harness


def persistence_test(target):
    command = ["cargo", "test", "--locked", "-p", harness.CORE, "--features", "persistence",
               "--test", target, "--no-run", "--message-format=json"]
    output = subprocess.check_output(command, cwd=ROOT, text=True)
    return harness.core_test_executable(ROOT, target, output)
