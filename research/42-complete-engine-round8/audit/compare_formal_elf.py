#!/usr/bin/env python3
"""Read-only, CPU-8 extraction of the four relevant frozen formal ELF symbols.

This does not execute the benchmark.  Normalization resolves PC-relative
references; it does not rename registers, stack slots, callees, or basic blocks.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess


EXPECTED = "eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4"
SYMBOLS = {
    "f7_insert_mutate": (0x18E960, 0x5CD),
    "nazo_insert_mutate": (0x1901D0, 0x5CD),
    "f7_worker": (0x1978B0, 0x2FA5),
    "nazo_worker": (0x19D550, 0x2CD2),
}
# The full worker symbol is retained. These narrower, DWARF-checked ranges make
# the ordinary paths reviewable without presenting transaction code as read code.
FOCUS = {
    "read_entry": ((0x198441, 0x1984C9), (0x19E10D, 0x19E190)),
    "read_probe": ((0x199452, 0x199527), (0x19F06C, 0x19F144)),
    "read_consume_unlock": ((0x1997E3, 0x199827), (0x19F33A, 0x19F386)),
    "mixed_read_entry": ((0x1995F0, 0x199678), (0x19F14B, 0x19F1CE)),
    "mixed_read_probe": ((0x199AE4, 0x199BB9), (0x19F41B, 0x19F4F3)),
    "mixed_read_consume": ((0x199D5F, 0x199D8E), (0x19F838, 0x19F865)),
    "write_allocate_copy": ((0x199290, 0x199326), (0x19EF08, 0x19EF9E)),
    "write_mutate_drop": ((0x19976A, 0x1997DA), (0x19F2BE, 0x19F331)),
}
MASK64 = (1 << 64) - 1


def sha(data):
    return hashlib.sha256(data).hexdigest()


def command(argv, stdin=None):
    p = subprocess.run(argv, input=stdin, text=True, capture_output=True, check=True)
    if p.stderr.strip():
        raise RuntimeError(f"unexpected stderr from {argv}: {p.stderr}")
    return p.stdout


class Elf:
    """Minimal little-endian ELF64 reader for bytes and relocation identities."""

    def __init__(self, data):
        self.data = data
        assert data[:6] == b"\x7fELF\x02\x01"
        h = struct.unpack_from("<HHIQQQIHHHHHH", data, 16)
        assert h[1] == 62  # EM_X86_64
        self.type = h[0]
        self.sections = []
        for i in range(h[11]):
            s = struct.unpack_from("<IIQQQQIIQQ", data, h[5] + i * h[10])
            self.sections.append(dict(zip(
                ("name_offset", "type", "flags", "addr", "offset", "size",
                 "link", "info", "align", "entsize"), s)))
        names = self.section_bytes(self.sections[h[12]])
        for s in self.sections:
            s["name"] = self.string(names, s["name_offset"])
        self.relocations = {}
        for s in self.sections:
            if s["type"] != 4:  # SHT_RELA
                continue
            symtab = self.sections[s["link"]]
            strings = self.section_bytes(self.sections[symtab["link"]])
            for off in range(s["offset"], s["offset"] + s["size"], s["entsize"]):
                addr, info, addend = struct.unpack_from("<QQq", data, off)
                symindex = info >> 32
                name = None
                if symindex:
                    nameoff = struct.unpack_from("<I", data,
                        symtab["offset"] + symindex * symtab["entsize"])[0]
                    name = self.string(strings, nameoff)
                self.relocations[addr] = {
                    "type": info & 0xFFFFFFFF, "addend": addend, "symbol": name}

    @staticmethod
    def string(buf, offset):
        return buf[offset:buf.index(b"\0", offset)].decode("utf-8")

    def section_bytes(self, section):
        return self.data[section["offset"]:section["offset"] + section["size"]]

    def read(self, address, size):
        for s in self.sections:
            if s["type"] != 8 and s["addr"] <= address and address + size <= s["addr"] + s["size"]:
                off = s["offset"] + address - s["addr"]
                return self.data[off:off + size]
        raise ValueError(f"unmapped ELF virtual address {address:#x}+{size:#x}")

    def pointer(self, address):
        r = self.relocations.get(address)
        if r and r["type"] == 8:  # R_X86_64_RELATIVE
            return r["addend"]
        return struct.unpack("<Q", self.read(address, 8))[0]

    def location(self, address):
        raw = self.read(address, 24)
        _, length, line, column = struct.unpack("<QQII", raw)
        assert 0 < length < 4096
        file_address = self.pointer(address)
        filename = self.read(file_address, length).decode("utf-8")
        return {"address": hex(address), "raw_24_bytes": raw.hex(),
                "file_address": hex(file_address), "file": filename,
                "line": line, "column": column}


def parse_nm(text):
    result = {}
    for line in text.splitlines():
        m = re.match(r"([0-9a-f]+) ([0-9a-f]+) (\S) (.*)", line)
        if m:
            result.setdefault(int(m[1], 16), []).append({
                "size": int(m[2], 16), "type": m[3], "name": m[4]})
    return result


def instruction_rows(text, start, size):
    result = []
    for line in text.splitlines():
        m = re.match(r"\s*([0-9a-f]+):\s*((?:[0-9a-f]{2} )+)\s*(.*)", line)
        if not m:
            continue
        address = int(m[1], 16)
        raw = bytes.fromhex(m[2])
        asm = m[3].split(" <", 1)[0].split(" #", 1)[0].rstrip()
        rip_targets = []

        def resolve_rip(match):
            displacement = int(match[2], 16) * (1 if match[1] == "+" else -1)
            target = (address + len(raw) + displacement) & MASK64
            rip_targets.append(target)
            return f"[RIP->0x{target:x}]"

        normal = re.sub(r"\[rip([+-])0x([0-9a-f]+)\]", resolve_rip, asm)
        branch = re.match(r"((?:j\w+|call)\s+)([0-9a-f]+)$", normal)
        direct_target = None
        if branch:
            direct_target = int(branch[2], 16)
            target = (f"SELF+0x{direct_target - start:x}"
                      if start <= direct_target < start + size
                      else f"TARGET:0x{direct_target:x}")
            normal = branch[1] + target
        result.append({"address": address, "offset": address - start,
            "bytes": raw, "asm": asm, "normalized": normal,
            "rip_targets": rip_targets, "direct_target": direct_target})
    assert result[0]["address"] == start
    assert result[-1]["address"] + len(result[-1]["bytes"]) == start + size
    for a, b in zip(result, result[1:]):
        assert a["address"] + len(a["bytes"]) == b["address"]
    return result


def raw_tsv(rows):
    return "address\toffset\tbytes\tinstruction\n" + "".join(
        f"0x{r['address']:x}\t0x{r['offset']:x}\t{r['bytes'].hex(' ')}\t{r['asm']}\n"
        for r in rows)


def normalized_tsv(rows):
    return "offset\tlength\tnormalized_instruction\n" + "".join(
        f"0x{r['offset']:x}\t{len(r['bytes'])}\t{r['normalized']}\n" for r in rows)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--elf", type=Path,
        default=Path("/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench"))
    p.add_argument("--output", type=Path,
        default=Path(__file__).resolve().parent / "elf-static")
    args = p.parse_args()
    os.sched_setaffinity(0, {8})
    data = args.elf.read_bytes()
    assert sha(data) == EXPECTED, "refuse an ELF other than the measured formal ELF"
    elf = Elf(data)
    args.output.mkdir(parents=True, exist_ok=True)
    raw_symbols = parse_nm(command(["nm", "-n", "-S", "--defined-only", str(args.elf)]))
    named_symbols = parse_nm(command(["nm", "-n", "-S", "-C", "--defined-only", str(args.elf)]))
    repo = Path(__file__).resolve().parents[3]
    receipt = repo / "research/42-complete-engine-round8/bench/build-final.json"
    frozen = json.loads(receipt.read_text())
    assert frozen["binary_sha256"] == EXPECTED
    sources = {}
    for name, expected in frozen["source_after"].items():
        actual = sha((repo / name).read_bytes())
        sources[name] = {"expected": expected, "actual": actual, "matches": expected == actual}
    assert all(x["matches"] for x in sources.values()), "local source differs from formal receipt"

    rows_by_label = {}
    metadata = {"scope": "static extraction only; no benchmark execution or compilation",
        "elf_path": str(args.elf), "elf_sha256": EXPECTED, "elf_size": len(data),
        "elf_type": elf.type, "cpu_affinity": sorted(os.sched_getaffinity(0)),
        "build_receipt_sha256": sha(receipt.read_bytes()), "sources": sources,
        "method": {
            "raw": "Numeric instruction operands and exact bytes retained; redundant angle-bracket symbol display names removed, full selected symbol names below.",
            "normalization": [
                "Only direct branches/calls into the current symbol use SELF+byte_offset.",
                "External direct branch/call addresses stay absolute TARGET:address.",
                "RIP-relative operands resolve to exact absolute link-time destinations modulo 2^64.",
                "Instruction lengths, registers, stack/member offsets, constants, opcode names, nops and ordering are retained.",
                "No register alpha-renaming, panic-data merging, external-callee equivalence merging or basic-block remapping is used."],
            "not_claimed": "These static instructions are not dynamic instruction counts, samples, cycles or regression causation."},
        "tools": {x: command([x, "--version"]).splitlines()[0] for x in ("nm", "objdump", "addr2line", "readelf")},
        "elf_notes": command(["readelf", "-n", str(args.elf)]), "symbols": {}}
    for label, (start, size) in SYMBOLS.items():
        found = [s for s in raw_symbols[start] if s["size"] == size]
        assert len(found) == 1
        named = [s for s in named_symbols[start] if s["size"] == size]
        assert len(named) == 1
        argv = ["objdump", "-d", "-w", "-C", "-Mintel",
                f"--start-address={start}", f"--stop-address={start+size}", str(args.elf)]
        rows = instruction_rows(command(argv), start, size)
        raw = b"".join(r["bytes"] for r in rows)
        assert raw == elf.read(start, size)
        rows_by_label[label] = rows
        raw_text, normal_text = raw_tsv(rows), normalized_tsv(rows)
        (args.output / f"{label}.raw.tsv").write_text(raw_text)
        (args.output / f"{label}.normalized.tsv").write_text(normal_text)
        calls = []
        for r in rows:
            if not (r["asm"].startswith("call ") or r["asm"].startswith("jmp ")):
                continue
            t = r["direct_target"]
            if t is not None and not start <= t < start + size:
                calls.append({"site": hex(r["address"]), "kind": "direct",
                    "target": hex(t), "target_symbols": named_symbols.get(t, [])})
            elif r["rip_targets"]:
                cell = r["rip_targets"][0]
                relocation = elf.relocations.get(cell)
                target = elf.pointer(cell)
                calls.append({"site": hex(r["address"]), "kind": "RIP-indirect",
                    "cell": hex(cell), "relocation": relocation,
                    "link_time_pointer": hex(target),
                    "target_symbols": named_symbols.get(target, []) if target else [],
                    "resolution": ("dynamic symbol; runtime address is not in the ELF"
                        if relocation and relocation["symbol"] else "link-time pointer/relative relocation")})
        metadata["symbols"][label] = {"address": hex(start), "size": size,
            "mangled": found[0]["name"], "demangled": named[0]["name"],
            "instruction_count": len(rows), "raw_bytes_sha256": sha(raw),
            "raw_tsv_sha256": sha(raw_text.encode()),
            "normalized_tsv_sha256": sha(normal_text.encode()),
            "extraction_command": argv, "external_calls_or_tail_jumps": calls}

    a, b = rows_by_label["f7_insert_mutate"], rows_by_label["nazo_insert_mutate"]
    assert len(a) == len(b)
    differences = []
    raw_changed = 0
    for x, y in zip(a, b):
        assert x["offset"] == y["offset"] and len(x["bytes"]) == len(y["bytes"])
        raw_changed += x["bytes"] != y["bytes"]
        if x["normalized"] != y["normalized"]:
            differences.append({"offset": hex(x["offset"]),
                "f7": {"address": hex(x["address"]), "bytes": x["bytes"].hex(" "),
                       "normalized": x["normalized"], "location": elf.location(x["rip_targets"][0])},
                "nazo": {"address": hex(y["address"]), "bytes": y["bytes"].hex(" "),
                         "normalized": y["normalized"], "location": elf.location(y["rip_targets"][0])}})
    metadata["insert_mutate_comparison"] = {
        "raw_bytes_equal": elf.read(*SYMBOLS["f7_insert_mutate"]) == elf.read(*SYMBOLS["nazo_insert_mutate"]),
        "instruction_count_each": len(a), "instructions_with_raw_byte_differences": raw_changed,
        "strict_normalized_differences": differences,
        "strict_normalized_equal_instructions": len(a) - len(differences)}
    metadata["workload_jump_tables"] = {}
    for side, address in (("f7", 0x25E58), ("nazo", 0x25EC4)):
        # Work::Tx2 (7) is handled before this seven-entry switch. Read (0),
        # Miss (1), Write (2), ChangingWrite (3), Mixed50 (4), TtlRead (5), Churn (6).
        raw = elf.read(address, 7 * 4)
        targets = [address + value for value in struct.unpack("<7i", raw)]
        start, size = SYMBOLS[f"{side}_worker"]
        assert all(start <= x < start + size for x in targets)
        metadata["workload_jump_tables"][side] = {"address": hex(address),
            "raw_28_bytes": raw.hex(), "targets_by_discriminant_0_to_6": [hex(x) for x in targets]}
    focus_addresses = []
    metadata["focus"] = {}
    for name, spans in FOCUS.items():
        metadata["focus"][name] = {}
        for side, (lo, hi) in zip(("f7", "nazo"), spans):
            rows = [r for r in rows_by_label[f"{side}_worker"] if lo <= r["address"] < hi]
            assert rows[0]["address"] == lo and rows[-1]["address"] + len(rows[-1]["bytes"]) == hi
            (args.output / f"{name}.{side}.tsv").write_text(raw_tsv(rows))
            metadata["focus"][name][side] = {"start": hex(lo), "end_exclusive": hex(hi),
                "instructions": len(rows), "bytes": hi-lo}
            focus_addresses.extend([lo, rows[-1]["address"]])
    focus_addresses.extend([0x1982AA, 0x19DF82, 0x199287, 0x19EEFF, 0x1997A2,
        0x19F2F6, 0x19F0BD, 0x19F46C, 0x19F376, 0x198470, 0x19E137,
        0x19961F, 0x19F175, 0x199808, 0x19F35D, 0x199D84, 0x19F85B])
    for d in differences:
        focus_addresses.extend([int(d[side]["address"], 16) for side in ("f7", "nazo")])
    focus_addresses = sorted(set(focus_addresses))
    dwarf_argv = ["addr2line", "-a", "-f", "-i", "-C", "-e", str(args.elf)]
    dwarf = command(dwarf_argv, "\n".join(hex(x) for x in focus_addresses) + "\n")
    (args.output / "dwarf_focus.txt").write_text(dwarf)
    metadata["dwarf"] = {"command": dwarf_argv,
        "stdin_addresses": [hex(x) for x in focus_addresses], "sha256": sha(dwarf.encode())}
    metadata["script_sha256"] = sha(Path(__file__).read_bytes())
    metadata["artifacts"] = {p.name: {"sha256": sha(p.read_bytes()), "bytes": p.stat().st_size}
        for p in sorted(args.output.iterdir()) if p.name != "comparison.json" and p.is_file()}
    (args.output / "comparison.json").write_text(json.dumps(metadata, indent=2) + "\n")
    print(json.dumps({"elf_sha256": EXPECTED,
        "symbols": {k: {q: v[q] for q in ("address", "size", "instruction_count")}
                    for k,v in metadata["symbols"].items()},
        "mutate_differences": len(differences), "output": str(args.output)}))


if __name__ == "__main__":
    main()
