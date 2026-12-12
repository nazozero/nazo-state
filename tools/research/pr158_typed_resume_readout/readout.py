#!/usr/bin/env python3
"""Bounded, one-attempt Range extraction of an immutable Actions artifact."""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import signal
import stat
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zlib

HERE = Path(__file__).resolve().parent


class Hold(Exception):
    """Only controlled messages from this class may enter the public receipt."""


def require(ok, message):
    if not ok:
        raise Hold(message)


def digest(body):
    return hashlib.sha256(body).hexdigest()


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".partial")
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def selected(relative):
    exact = {
        "status.json", "machine-qualification.json",
        "measurements/plan.json", "measurements/result.json",
        "measurements/status.json", "measurements/aa-eligibility.json",
        "measurements/owned-execution.json",
        "measurements/measurements/aa/summary.json",
        "measurements/measurements/ab/summary.json",
        "measurements/measurements/aa/paired.csv",
        "measurements/measurements/ab/paired.csv",
    }
    if relative in exact:
        return True
    # Build metadata only; no cargo JSONL, ELF, retained .rlib/.rmeta/.so or log.
    if relative.startswith("build/") and relative.endswith(".json"):
        return True
    if relative.startswith("build/commands/") and relative.endswith(".stdout"):
        name = PurePosixPath(relative).name
        return re.fullmatch(
            r"\d+-(?:(?:rustc-version|compiler-version|cargo-version)"
            r"|metadata-(?:baseline|candidate)"
            r"|(?:baseline|candidate)-(?:native-shards|shards)"
            r"|(?:baseline|candidate)-cache-(?:embedded|tcp)-oracle-(?:list|exact))\.stdout",
            name,
        ) is not None
    return False


def scope_selected(relative, frozen):
    mode = frozen.get("selection_mode", "original-small-records")
    require(mode in ("original-small-records", "required-only"), "unknown readout selection mode")
    return relative in frozen["required"] if mode == "required-only" else selected(relative)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class Network:
    def __init__(self, frozen, receipt, checkpoint):
        self.frozen, self.receipt, self.checkpoint = frozen, receipt, checkpoint
        self.limits = frozen["limits"]
        self.started = time.monotonic()
        self.opener = urllib.request.build_opener(NoRedirect())
        self.token = os.environ.get("GITHUB_TOKEN", "")
        require(bool(self.token), "GITHUB_TOKEN is missing")
        self.url = None
        self.total = frozen["artifact"]["size_in_bytes"]
        self.range_bytes = 0
        self.network_bytes = 0

    def response(self, request):
        require(time.monotonic() - self.started < self.limits["seconds"],
                "readout deadline exceeded")
        try:
            return self.opener.open(request, timeout=30)
        except urllib.error.HTTPError as error:
            # Consume no error body. In particular, never expose Location or URL.
            return error
        except Exception as error:
            raise Hold("transport failed: " + type(error).__name__) from None

    def api(self, suffix, redirect=False):
        request = urllib.request.Request(
            "https://api.github.com/repos/" + self.frozen["repository"] + suffix,
            headers={"Authorization": "Bearer " + self.token,
                     "Accept": "application/vnd.github+json",
                     "X-GitHub-Api-Version": "2022-11-28",
                     "User-Agent": "pr158-immutable-small-readout",
                     "Accept-Encoding": "identity"},
        )
        with self.response(request) as response:
            if redirect:
                require(response.status == 302, "artifact locator did not return HTTP 302")
                location = response.headers.get("Location", "")
                parsed = urllib.parse.urlsplit(location)
                host = parsed.hostname or ""
                allowed = (host.endswith(".blob.core.windows.net")
                           or host.endswith(".githubusercontent.com")
                           or re.fullmatch(r".+\.s3(?:\.[a-z0-9-]+)?\.amazonaws\.com", host))
                require(parsed.scheme == "https" and allowed
                        and parsed.port in (None, 443) and parsed.username is None
                        and parsed.password is None and not parsed.fragment,
                        "artifact locator is outside the frozen HTTPS storage boundary")
                self.url = location
                self.receipt.setdefault("api_reads", []).append(
                    dict(kind="artifact-locator", http_status=302, body_bytes=0))
                self.checkpoint()
                return None
            require(response.status == 200, "metadata HTTP status: " + str(response.status))
            body = response.read(self.limits["api_bytes"] + 1)
            self.network_bytes += len(body)
            self.receipt.setdefault("api_reads", []).append(
                dict(kind=suffix.split("/")[2], http_status=200, body_bytes=len(body),
                     sha256=digest(body)))
            self.checkpoint()
            require(len(body) <= self.limits["api_bytes"], "metadata response exceeds cap")
            return json.loads(body)

    @staticmethod
    def response_headers(status, headers, start, length, total):
        require(status == 206, "range response was not HTTP 206; body not consumed")
        require(headers.get("Content-Encoding", "identity") == "identity",
                "range response content encoding is not identity")
        expected = "bytes " + str(start) + "-" + str(start + length - 1) + "/" + str(total)
        require(headers.get("Content-Range") == expected, "Content-Range identity mismatch")
        require(headers.get("Content-Length") == str(length), "range Content-Length mismatch")

    def read(self, start, length, purpose):
        require(self.url is not None, "range locator is absent")
        require(0 <= start < self.total and 0 < length <= self.total - start,
                "requested range is outside the immutable artifact")
        ranges = self.receipt["ranges"]
        require(len(ranges) < self.limits["range_requests"], "range request count cap reached")
        require(self.range_bytes + length <= self.limits["total_range_bytes"],
                "range transfer cap reached")
        require(self.network_bytes + length <= self.limits["total_network_bytes"],
                "total network transfer cap reached")
        self.range_bytes += length
        record = dict(start=start, length=length, purpose=purpose, status="requested")
        ranges.append(record)
        self.checkpoint()
        request = urllib.request.Request(
            self.url, headers={"Range": "bytes=" + str(start) + "-" + str(start + length - 1),
                               "Accept-Encoding": "identity",
                               "User-Agent": "pr158-immutable-small-readout"},
        )
        with self.response(request) as response:
            record.update(http_status=response.status,
                          content_range=response.headers.get("Content-Range"),
                          content_length=response.headers.get("Content-Length"))
            self.checkpoint()
            self.response_headers(response.status, response.headers, start, length, self.total)
            body = response.read(length + 1)
            self.network_bytes += len(body)
            record["received_bytes"] = len(body)
            require(len(body) == length, "short or oversized range body")
            record.update(status="complete", sha256=digest(body))
            self.checkpoint()
            return body


def metadata(network, frozen, receipt):
    run = network.api("/actions/runs/" + str(frozen["run_id"]) + "/attempts/1")
    job = network.api("/actions/jobs/" + str(frozen["job_id"]))
    artifact = network.api("/actions/artifacts/" + str(frozen["artifact"]["id"]))
    # Save only public identity fields. The signed download URL is never retained.
    receipt["metadata"] = {
        "run": {k: run.get(k) for k in ("id", "head_sha", "run_attempt", "status", "conclusion", "path")},
        "job": {k: job.get(k) for k in ("id", "run_id", "run_attempt", "head_sha", "status",
                                     "conclusion", "name", "started_at", "completed_at")},
        "artifact": {k: artifact.get(k) for k in ("id", "name", "size_in_bytes", "digest", "expired")},
        "artifact_workflow_run": {k: artifact.get("workflow_run", {}).get(k) for k in ("id", "head_sha")},
    }
    network.checkpoint()
    require(run.get("id") == frozen["run_id"] and run.get("run_attempt") == frozen["run_attempt"]
            and run.get("head_sha") == frozen["producer_head"]
            and run.get("status") == "completed" and run.get("conclusion") == "success"
            and run.get("path") == frozen["producer_workflow"], "frozen producer run mismatch")
    require(job.get("id") == frozen["job_id"] and job.get("run_id") == frozen["run_id"]
            and job.get("run_attempt") == frozen["run_attempt"]
            and job.get("head_sha") == frozen["producer_head"]
            and job.get("status") == "completed" and job.get("conclusion") == "success",
            "frozen producer job mismatch")
    require(all(artifact.get(k) == v for k, v in frozen["artifact"].items())
            and artifact.get("expired") is False
            and artifact.get("workflow_run", {}).get("id") == frozen["run_id"]
            and artifact.get("workflow_run", {}).get("head_sha") == frozen["producer_head"],
            "frozen artifact metadata mismatch")
    receipt["metadata_verified"] = True
    network.checkpoint()
    network.api("/actions/artifacts/" + str(frozen["artifact"]["id"]) + "/zip", redirect=True)


def extras(raw):
    fields, position = {}, 0
    while position < len(raw):
        require(position + 4 <= len(raw), "truncated ZIP extra field")
        kind, size = struct.unpack_from("<HH", raw, position)
        position += 4
        require(position + size <= len(raw) and kind not in fields,
                "duplicate or truncated ZIP extra field")
        fields[kind] = raw[position:position + size]
        position += size
    return fields


def zip64_values(raw, values, sentinels):
    fields = extras(raw)
    wide, cursor, result = fields.get(1, b""), 0, []
    for value, sentinel, width in zip(values, sentinels, (8, 8, 8, 4)):
        if value == sentinel:
            require(cursor + width <= len(wide), "missing ZIP64 entry value")
            value = int.from_bytes(wide[cursor:cursor + width], "little")
            cursor += width
        result.append(value)
    return result


def safe_name(raw, flags):
    name = raw.decode("utf-8" if flags & 0x800 else "cp437")
    parts = name.removesuffix("/").split("/")
    require(name and len(raw) <= 1024 and not name.startswith("/")
            and "\\" not in name and ":" not in name
            and all(ord(ch) >= 32 and ord(ch) != 127 for ch in name)
            and all(part not in ("", ".", "..") for part in parts),
            "unsafe ZIP member path")
    return name


class Directory:
    def __init__(self, reader, frozen, receipt, output, checkpoint):
        self.reader, self.frozen, self.receipt = reader, frozen, receipt
        self.output, self.checkpoint = output, checkpoint
        self.total = frozen["artifact"]["size_in_bytes"]
        self.limits = frozen["limits"]
        self.cd_start = None

    def read(self):
        size = min(self.total, 65557)
        tail = self.reader.read(self.total - size, size, "zip-eocd-tail")
        index = tail.rfind(b"PK\x05\x06")
        require(index >= 0 and index + 22 <= len(tail), "ZIP EOCD is absent or truncated")
        fields = struct.unpack_from("<4s4H2IH", tail, index)
        _, disk, cd_disk, count_disk, count, cd_size, offset, comment = fields
        require(index + 22 + comment == len(tail), "ZIP EOCD/comment does not end at artifact size")
        # The bounded tail can include unselected payload bytes. Retain only
        # actual ZIP end metadata, never that incidental payload fragment.
        (self.output / "end-of-central-directory.bin").write_bytes(tail[index:])
        require(disk == cd_disk == 0, "multi-disk ZIP is unsupported")
        eocd_at = self.total - size + index
        boundary = eocd_at
        if count == 65535 or count_disk == 65535 or cd_size == 0xffffffff or offset == 0xffffffff:
            require(eocd_at >= 20, "ZIP64 locator is truncated")
            locator = self.reader.read(eocd_at - 20, 20, "zip64-locator")
            signature, locator_disk, position, disks = struct.unpack("<4sIQI", locator)
            require(signature == b"PK\x06\x07" and locator_disk == 0 and disks == 1,
                    "ZIP64 locator identity mismatch")
            wide = self.reader.read(position, 56, "zip64-eocd")
            (self.output / "zip64-locator.bin").write_bytes(locator)
            (self.output / "zip64-eocd.bin").write_bytes(wide)
            values = struct.unpack("<4sQ2H2I4Q", wide)
            require(values[0] == b"PK\x06\x06" and values[1] == 44
                    and values[4] == values[5] == 0 and position + 56 == eocd_at - 20,
                    "ZIP64 EOCD layout unsupported")
            count_disk, count, cd_size, offset = values[6:]
            boundary = position
        require(count_disk == count and 0 < count <= self.limits["directory_members"],
                "ZIP directory count outside frozen limit")
        require(0 < cd_size <= self.limits["central_directory_bytes"]
                and offset + cd_size == boundary, "ZIP directory layout or size exceeds scope")
        self.cd_start = offset
        body = self.reader.read(offset, cd_size, "zip-central-directory")
        (self.output / "central-directory.bin").write_bytes(body)
        self.receipt["zip_directory"] = dict(offset=offset, bytes=cd_size,
                                           members=count, sha256=digest(body))
        self.checkpoint()
        if "directory_pin" in self.frozen:
            require(self.receipt["zip_directory"] == self.frozen["directory_pin"],
                    "ZIP directory differs from the previously verified metadata")
        entries, names, local_offsets, position = [], set(), set(), 0
        for _ in range(count):
            require(position + 46 <= len(body), "truncated central directory record")
            values = struct.unpack_from("<4s6H3I5H2I", body, position)
            (signature, made, needed, flags, method, _, _, crc, compressed, size,
             name_size, extra_size, comment_size, disk, _, external, local) = values
            require(signature == b"PK\x01\x02", "invalid central directory signature")
            end = position + 46 + name_size + extra_size + comment_size
            require(end <= len(body), "truncated central directory variable fields")
            raw_name = body[position + 46:position + 46 + name_size]
            extra = body[position + 46 + name_size:position + 46 + name_size + extra_size]
            name = safe_name(raw_name, flags)
            size, compressed, local, disk = zip64_values(
                extra, (size, compressed, local, disk),
                (0xffffffff, 0xffffffff, 0xffffffff, 65535))
            require(name not in names and local not in local_offsets, "duplicate ZIP member or offset")
            require(disk == 0 and not flags & ~0x80e and method in (0, 8),
                    "encrypted or unsupported ZIP member")
            mode = external >> 16 if made >> 8 == 3 else 0
            kind = stat.S_IFMT(mode)
            require(kind in (0, stat.S_IFREG, stat.S_IFDIR), "ZIP link or special file is forbidden")
            require((kind != stat.S_IFDIR or name.endswith("/"))
                    and local + 30 + name_size <= offset, "ZIP member layout mismatch")
            names.add(name)
            local_offsets.add(local)
            entries.append(dict(name=name, raw_name=raw_name, flags=flags, method=method,
                                crc32=crc, compressed=compressed, bytes=size, offset=local,
                                directory=name.endswith("/")))
            position = end
        require(position == len(body), "extra bytes in central directory")
        boundaries = sorted(local_offsets) + [offset]
        next_offset = dict(zip(boundaries, boundaries[1:]))
        for entry in entries:
            entry["next_offset"] = next_offset[entry["offset"]]
        prefix = self.frozen["prefix"]
        candidates = [entry for entry in entries if not entry["directory"]
                      and entry["name"].startswith(prefix)
                      and scope_selected(entry["name"][len(prefix):], self.frozen)]
        require(len(candidates) <= self.limits["selected_members"], "selected member count exceeds cap")
        require(sum(entry["bytes"] for entry in candidates) <= self.limits["total_uncompressed_bytes"],
                "selected uncompressed total exceeds cap")
        for entry in candidates:
            require(entry["bytes"] <= self.limits["member_uncompressed_bytes"]
                    and entry["compressed"] <= self.limits["member_compressed_bytes"],
                    "selected member exceeds per-file cap")
        self.receipt["selection"] = [
            {k: e[k] for k in ("name", "bytes", "compressed", "offset")} for e in candidates]
        self.receipt["missing_required"] = [
            name for name in self.frozen["required"] if prefix + name not in names]
        self.checkpoint()
        return candidates

    def extract(self, entry):
        fixed = self.reader.read(entry["offset"], 30, "local-header")
        values = struct.unpack("<4s5H3I2H", fixed)
        signature, _, flags, method, _, _, crc, compressed, size, name_len, extra_len = values
        require(signature == b"PK\x03\x04" and flags == entry["flags"]
                and method == entry["method"] and name_len == len(entry["raw_name"]),
                "local and central headers disagree")
        require(extra_len <= 65535, "local extra field exceeds ZIP limit")
        start = entry["offset"] + 30
        length = name_len + extra_len + entry["compressed"]
        require(start + length <= min(self.cd_start, entry["next_offset"]),
                "selected member overlaps the next ZIP record")
        data = self.reader.read(start, length, "selected-member")
        require(data[:name_len] == entry["raw_name"], "local member name differs")
        size, compressed = zip64_values(data[name_len:name_len + extra_len],
                                       (size, compressed), (0xffffffff, 0xffffffff))
        if not flags & 8:
            require((crc, compressed, size) == (entry["crc32"], entry["compressed"], entry["bytes"]),
                    "local ZIP size or CRC differs")
        packed = data[name_len + extra_len:]
        if method == 0:
            body = packed
        else:
            decompressor = zlib.decompressobj(-15)
            body = decompressor.decompress(packed, entry["bytes"] + 1)
            require(decompressor.eof and not decompressor.unused_data
                    and not decompressor.unconsumed_tail, "truncated or overlong deflate member")
        require(len(body) == entry["bytes"] and zlib.crc32(body) & 0xffffffff == entry["crc32"],
                "selected member size/CRC mismatch")
        destination = self.output / "selected" / entry["name"]
        destination.parent.mkdir(parents=True, exist_ok=True)
        require(not destination.exists(), "selected output collision")
        destination.write_bytes(body)
        self.receipt["members"].append(dict(name=entry["name"], bytes=len(body),
                                           sha256=digest(body), crc32=f"{entry['crc32']:08x}",
                                           crc32_verified=True, original_bytes=True))
        self.checkpoint()


def summary(output, receipt, frozen):
    if frozen.get("selection_mode") == "required-only":
        print(json.dumps(dict(artifact_id=frozen["artifact"]["id"],
                              producer=frozen["producer_head"], verified_members=len(receipt["members"]),
                              readout_status=receipt["status"], performance_accepted=False)))
        return
    root = output / "selected" / frozen["prefix"]
    paths = ["status.json", "machine-qualification.json", "measurements/result.json",
             "measurements/aa-eligibility.json", "measurements/owned-execution.json"]
    allowed = {"status", "stage", "performance_accepted", "baseline_rebuilt", "timing_windows",
               "observed_rows", "eligible", "rejected", "all_aa_before_ab", "retry",
               "complete", "returncode", "group_absent", "source_receipt_sha256"}
    result = {}
    for name in paths:
        path = root / name
        if path.is_file():
            value = json.loads(path.read_bytes())
            require(isinstance(value, dict), "selected status record is not an object")
            result[name] = {key: value[key] for key in sorted(allowed & value.keys())}
    receipt["existing_record_extract"] = result
    save(output / "existing-record-extract.json", dict(
        original_source_sha256={name: digest((root / name).read_bytes()) for name in result},
        copied_fields_only=True, benchmark_recomputed=False, records=result))
    # The detailed selected records and AA/AB summaries remain in the small artifact.
    compact = {name: {key: value[key] for key in ("status", "stage", "timing_windows", "observed_rows", "complete")
                     if key in value} for name, value in result.items()}
    print(json.dumps(dict(artifact_id=frozen["artifact"]["id"],
                          producer=frozen["producer_head"], existing_records=compact,
                          readout_status=receipt["status"], performance_accepted=False)))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--scope-file", type=Path, default=HERE / "frozen.json")
    args = parser.parse_args(argv)
    output = args.output.resolve()
    require(not output.exists(), "readout output must be a new directory")
    output.mkdir(parents=True)
    require(args.scope_file.is_file() and args.scope_file.stat().st_size <= 262144,
            "missing or oversized frozen scope")
    scope_bytes = args.scope_file.read_bytes()
    frozen = json.loads(scope_bytes)
    receipt = dict(schema="pr158-typed-resume-small-readout-receipt-v1", status="HOLD",
                   frozen=frozen, metadata_verified=False, ranges=[], members=[],
                   reader_head=os.environ.get("GITHUB_SHA"),
                   scope_input=dict(path=str(args.scope_file.resolve()), bytes=len(scope_bytes),
                                    sha256=digest(scope_bytes)),
                   reader_inputs={name: digest((HERE / name).read_bytes())
                                  for name in ("readout.py", "frozen.json", "test_readout.py")},
                   whole_archive_body_sha256_verified=False, benchmark_recomputed=False,
                   product_executed=False, performance_accepted=False, automatic_retries=0)

    def checkpoint():
        save(output / "receipt.json", receipt)

    def interrupted(signum, frame):
        raise Hold("reader interrupted by signal " + str(signum))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    checkpoint()
    try:
        require(os.environ.get("GITHUB_REPOSITORY") == frozen["repository"], "reader repository mismatch")
        require(os.environ.get("GITHUB_RUN_ATTEMPT") == "1", "reader rerun is forbidden")
        network = Network(frozen, receipt, checkpoint)
        metadata(network, frozen, receipt)
        directory = Directory(network, frozen, receipt, output, checkpoint)
        entries = directory.read()
        for entry in entries:
            directory.extract(entry)
        require(not receipt["missing_required"], "required small records are absent")
        receipt["status"] = "SELECTED_ORIGINAL_RECORDS_VERIFIED"
        summary(output, receipt, frozen)
        checkpoint()
        return 0
    except BaseException as error:
        receipt.update(status="HOLD", failure=(str(error) if isinstance(error, Hold)
                                              else "reader failure: " + type(error).__name__))
        checkpoint()
        print(json.dumps(dict(status="HOLD", failure=receipt["failure"],
                              artifact_id=frozen["artifact"]["id"],
                              verified_members=len(receipt["members"]),
                              whole_archive_body_sha256_verified=False,
                              performance_accepted=False)))
        return 1


if __name__ == "__main__":
    sys.exit(main())
