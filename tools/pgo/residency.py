"""Refine a native Linux release layout using the training server's mapped pages."""
from mmap import PAGESIZE
from pathlib import Path
import random
import struct
from tempfile import TemporaryDirectory

from train import StartupTimeout, run, writers


class MappingUnavailable(Exception):
    """Procfs does not expose the child's mapped pages."""


def resident_pages(pid, binary):
    """Return executable page indices relative to the PIE load base, without PFNs."""
    proc = Path("/proc") / str(pid)
    page = PAGESIZE
    base = None
    pages = set()
    with (proc / "pagemap").open("rb") as entries:
        for line in (proc / "maps").read_text().splitlines():
            fields = line.split(maxsplit=5)
            if len(fields) != 6 or fields[5] != str(binary):
                continue
            start, end = (int(x, 16) for x in fields[0].split("-"))
            if int(fields[2], 16) == 0:
                base = start
            if "x" not in fields[1] or base is None:
                continue
            entries.seek(start // page * 8)
            data = entries.read((end - start) // page * 8)
            if len(data) != (end - start) // page * 8:
                raise MappingUnavailable("Incomplete pagemap")
            for i, (entry,) in enumerate(struct.iter_unpack("=Q", data)):
                if entry >> 63:
                    pages.add((start - base) // page + i)
    if not pages:
        raise MappingUnavailable("No executable pages visible")
    return pages


def refine(work, symbols, ranked, link, addresses):
    # IR profiles omit some out-of-line helpers. A page fault also maps nearby
    # cold code. Vary neighbours between links and intersect by symbol, never
    # by address. Page presence guides placement only, not execution counts.
    unique = {addr: name for name, addr in symbols.items()}
    cold = [name for addr, name in unique.items()
            if addr not in ranked and name.startswith("_R")]
    trained = list(ranked.values())
    page = PAGESIZE
    groups = {}
    for trial in range(5):
        if trial:
            random.Random(trial).shuffle(cold)
        binary = link(trained + cold if trial else trained)
        current = addresses(binary)

        def observe(pid, active):
            try:
                pages = resident_pages(pid, binary)
            except OSError as err:
                raise MappingUnavailable(str(err)) from err
            hits = {name for name, addr in current.items() if addr // page in pages}
            zone = (phase, active)
            if trial:
                groups[zone].intersection_update(hits)
            else:
                groups[zone] = hits

        for phase in ("writers", "everysec"):
            with TemporaryDirectory(dir=work) as tmp:
                try:
                    run(binary, Path(tmp), writers, phase, observe=observe)
                except StartupTimeout:
                    raise
                except (OSError, ValueError) as err:
                    # A protocol failure must not be mistaken for a linker fallback.
                    raise RuntimeError(f"{phase} layout training failed") from err

    priority = {}
    for zone, hits in enumerate(groups.values()):
        for name in hits:
            priority.setdefault(name, zone)
    extra = [n for n in sorted(cold, key=symbols.get) if n in priority]
    print(f"Resident layout: {len(extra)} additional Rust symbols")
    return sorted(trained + extra, key=lambda n: priority.get(n, len(groups)))
