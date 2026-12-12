"""Strict Cargo JSON records with explicitly retained verbose build-script output."""
import hashlib
import json
import re

_BUILD_SCRIPT_LINE = re.compile(r"\[([A-Za-z0-9_-]+) ([0-9][^\]\r\n]*)\] (.*)")

def parse_cargo_output(text):
    messages, annotations = [], []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip():
            continue
        try:
            item = json.loads(line)
        except json.JSONDecodeError as error:
            match = _BUILD_SCRIPT_LINE.fullmatch(line)
            if match is None:
                raise ValueError("unrecognized non-JSON Cargo stdout at line " + str(number)) from error
            annotations.append({"line": number, "package": match[1], "version": match[2],
                                "text": line, "sha256": hashlib.sha256(line.encode()).hexdigest()})
            continue
        if not isinstance(item, dict) or not isinstance(item.get("reason"), str):
            raise ValueError("invalid Cargo message shape at line " + str(number))
        messages.append(item)
    return messages, annotations
