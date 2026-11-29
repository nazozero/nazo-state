#!/usr/bin/env python3
"""Read a Q8 normal ELF without running it; emit compact native-path evidence.

Requires Python 3 and binutils. Keep the ELF outside the repository. The result
is a mechanical inventory, not a performance verdict or an independent review.
"""

import argparse
import hashlib
import itertools
import json
from pathlib import Path
import re
import struct
import subprocess


def command(*args):
    return subprocess.check_output(args, text=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    binary = str(args.binary.resolve())
    data = args.binary.read_bytes()
    if data[:6] != b"\x7fELF\x02\x01":
        raise ValueError("Expected a little-endian ELF64 file")
    if struct.unpack_from("<H", data, 18)[0] != 62:
        raise ValueError("Expected x86_64 machine code")

    symbols = {}
    for line in command("nm", "-S", "-C", "--defined-only", binary).splitlines():
        match = re.fullmatch(r"([0-9a-f]+) ([0-9a-f]+) \w (.*)", line)
        if match:
            symbols[match[3]] = (int(match[1], 16), int(match[2], 16))

    phoff = struct.unpack_from("<Q", data, 32)[0]
    phentsize, phnum = struct.unpack_from("<HH", data, 54)
    loads = []
    for index in range(phnum):
        segment = struct.unpack_from("<IIQQQQQQ", data, phoff + index * phentsize)
        if segment[0] == 1:
            loads.append((segment[3], segment[2], segment[5]))

    def read_address(address, size):
        for virtual, file_offset, file_size in loads:
            offset = address - virtual
            if 0 <= offset and offset + size <= file_size:
                return data[file_offset + offset:file_offset + offset + size]
        raise ValueError(f"Unmapped ELF address: {address:#x} size={size}")

    relocations = {}
    for line in command("readelf", "-Wr", binary).splitlines():
        match = re.fullmatch(r"\s*([0-9a-f]+)\s+\S+\s+R_X86_64_RELATIVE\s+([0-9a-f]+)\s*", line)
        if match:
            relocations[int(match[1], 16)] = int(match[2], 16)

    def location(address):
        try:
            pointer, length, line, column = struct.unpack("<QQII", read_address(address, 24))
            pointer = relocations.get(address, pointer)
            if length > 4096:
                raise ValueError("Not a plausible source location")
            return {
                "address": hex(address),
                "file": read_address(pointer, length).decode("utf-8"),
                "line": line,
                "column": column,
            }
        except (ValueError, UnicodeDecodeError) as error:
            return {"address": hex(address), "decode_error": str(error)}

    def disassemble(name):
        address, size = symbols[name]
        assembly = command("objdump", "-d", "-C", "--no-show-raw-insn",
                           f"--start-address={address}", f"--stop-address={address + size}", binary)
        instructions = []
        for line in assembly.splitlines():
            match = re.fullmatch(r"\s*([0-9a-f]+):\s+(.*)", line)
            if not match:
                continue
            instruction = match[2]
            body, _, comment = instruction.partition("#")
            body = re.sub(r"\s+<.*>$", "", body).strip()
            if "%rip" in body:
                absolute = re.match(r"\s*([0-9a-f]+)", comment)
                if absolute is None:
                    raise ValueError(f"Unresolved RIP reference: {line}")
                body = re.sub(r"-?0x[0-9a-f]+\(%rip\)", f"ABS[{absolute[1]}]", body)
            target = re.fullmatch(r"(j\w+|callq?|loop\w*)\s+([0-9a-f]+)(.*)", body)
            if target:
                number = int(target[2], 16)
                destination = f"SELF+{number-address:x}" if address <= number < address + size else f"ABS[{number:x}]"
                body = f"{target[1]} {destination}{target[3]}"
            instructions.append({
                "offset": int(match[1], 16) - address,
                "instruction": re.sub(r"\s+", " ", body),
                "raw": line.strip(),
            })
        return {"symbol": name, "address": hex(address), "bytes": size,
                "instruction_count": len(instructions), "instructions": instructions}

    methods = {}
    for version, value, method in itertools.product(("Old", "New"), ("Scalar", "Inline", "Boxed", "Owned"), ("read", "set", "sweep")):
        name = f"<nazo_capacity_round8::{version}Native<nazo_capacity_round8::{value}> as nazo_capacity_round8::Backend>::{method}"
        methods[version, value, method] = disassemble(name)

    sweeps = []
    for (version, value, method), item in methods.items():
        if method != "sweep":
            continue
        instructions = item["instructions"]
        sweeps.append({
            **{k: v for k, v in item.items() if k != "instructions"},
            "backend": "f7" if version == "Old" else "q8", "type": value,
            "stack_reservations": [x["raw"] for x in instructions if re.match(r"sub \$0x[0-9a-f]+,%rsp$", x["instruction"])],
            "call_instructions": [x["raw"] for x in instructions if x["instruction"].startswith("call ")],
        })

    comparisons = []
    for value, method in itertools.product(("Scalar", "Inline", "Boxed", "Owned"), ("read", "set")):
        old, new = (methods[version, value, method] for version in ("Old", "New"))
        differences = []
        for left, right in itertools.zip_longest(old["instructions"], new["instructions"]):
            if left and right and (left["offset"], left["instruction"]) == (right["offset"], right["instruction"]):
                continue
            difference = {"f7": left, "q8": right, "source_location_only": False}
            if left and right and left["offset"] == right["offset"]:
                left_target = re.search(r"ABS\[([0-9a-f]+)\]", left["instruction"])
                right_target = re.search(r"ABS\[([0-9a-f]+)\]", right["instruction"])
                shapes = [re.sub(r"ABS\[[0-9a-f]+\]", "ABS[*]", x["instruction"]) for x in (left, right)]
                if left_target and right_target and shapes[0] == shapes[1] and "%rip" in left["raw"] and "%rip" in right["raw"]:
                    locations = [location(int(x[1], 16)) for x in (left_target, right_target)]
                    difference["locations"] = locations
                    difference["source_location_only"] = (
                        locations[0].get("file", "").endswith("f7_store.rs")
                        and locations[1].get("file", "").endswith("src/store.rs")
                        and locations[0].get("line") == locations[1].get("line")
                        and locations[0].get("column") == locations[1].get("column"))
            differences.append(difference)
        comparisons.append({
            "type": value, "method": method,
            "f7": {k: v for k, v in old.items() if k != "instructions"},
            "q8": {k: v for k, v in new.items() if k != "instructions"},
            "same_symbol_address": old["address"] == new["address"],
            "normalized_equal": not differences,
            "only_decoded_source_location_differences": bool(differences) and all(d["source_location_only"] for d in differences),
            "differences": differences,
        })

    callsites = []
    for version, value in itertools.product(("Old", "New"), ("Scalar", "Inline", "Boxed", "Owned")):
        prefix = f"nazo_capacity_round8::run::<nazo_capacity_round8::{version}Native<nazo_capacity_round8::{value}>,"
        matches = [name for name in symbols if name.startswith(prefix) and name.endswith("}>")]
        if len(matches) != 1:
            raise ValueError(f"Expected exactly one native run method: {matches}")
        run = disassemble(matches[0])
        sweep_address = int(methods[version, value, "sweep"]["address"], 16)
        for instruction in run["instructions"]:
            if instruction["instruction"] != f"call ABS[{sweep_address:x}]":
                continue
            address = int(run["address"], 16) + instruction["offset"]
            callsites.append({"backend": "f7" if version == "Old" else "q8", "type": value,
                              "run_address": run["address"], "call_address": hex(address),
                              "target_address": hex(sweep_address), "instruction": instruction["raw"],
                              "dwarf_inline_stack": command("addr2line", "-e", binary, "-f", "-C", "-i", hex(address)).splitlines()})

    build_id = re.search(r"Build ID: (\w+)", command("readelf", "-n", binary))
    result = {
        "schema": 1,
        "binary_sha256": hashlib.sha256(data).hexdigest(),
        "binary_read_only_copy": binary,
        "build_id": build_id[1] if build_id else None,
        "elf_comment": command("readelf", "-p", ".comment", binary).strip(),
        "author_disclosure": "Extractor/reviewer also authored the one-line sweep candidate and three targeted correctness tests.",
        "normalization": "Keep every instruction, offset, register, constant and external target. Resolve RIP references to exact absolute ELF addresses; use SELF+offset only for in-function branches. Independently decode each differing RIP target as a possible Rust panic location.",
        "limitations": ["No binary execution, timings, allocator counts or PMU data.", "Caller specialized native sweep to budget=1.", "Different source locations, addresses and whole-program layout are not evidence of runtime equality.", "Rebind this evidence whenever the binary SHA changes."],
        "sweep_symbols": sweeps,
        "ordinary_comparisons": comparisons,
        "timed_sweep_callsites": callsites,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"binary_sha256": result["binary_sha256"], "output": str(args.output),
                      "sweep_symbols": len(sweeps), "timed_callsites": len(callsites),
                      "ordinary_pairs": len(comparisons),
                      "ordinary_source_location_only": all(c["only_decoded_source_location_differences"] for c in comparisons)}))


if __name__ == "__main__":
    main()
