"""Enumerate location-binding faults for an explicit home and a 4-byte shorter alternative."""
import json
from collections import Counter
from zlib import crc32


UUID = bytes(range(16))
HOMES = range(1, 128)


def u32(x):
    return x.to_bytes(4, "little")


def explicit(home, rows):
    # Explicit-address IEEE-CRC reference used before the address-folding ablation.
    body = UUID + u32(home) + rows
    return body + u32(crc32(body))


def folded(home, rows):
    # Omit the duplicate address bytes and use the expected path as checksum context.
    body = UUID + rows
    return body + u32(crc32(body) ^ home)


def crc32c_table():
    table = []
    for i in range(256):
        r = i
        for _ in range(8):
            r = (r >> 1) ^ (0x82F63B78 if r & 1 else 0)
        table.append(r)
    return table


CRC32C = crc32c_table()


def crc32c(body):
    r = 0xFFFFFFFF
    for b in body:
        r = (r >> 8) ^ CRC32C[(r ^ b) & 255]
    return r ^ 0xFFFFFFFF


def address_code(h):
    assert 0 < h < 1 << 31
    return (h << 1) | (h.bit_count() % 2)


def parity_folded(home, rows):
    body = UUID + rows
    return body + u32(crc32c(body) ^ address_code(home))


def valid_parity(raw, expected):
    return (len(raw) >= 20 and raw[:16] == UUID
            and raw[-4:] == u32(crc32c(raw[:-4]) ^ address_code(expected)))


def valid_explicit(raw, expected):
    return (len(raw) >= 24 and raw[:16] == UUID and raw[16:20] == u32(expected)
            and raw[-4:] == u32(crc32(raw[:-4])))


def valid_folded(raw, expected):
    return (len(raw) >= 20 and raw[:16] == UUID
            and raw[-4:] == u32(crc32(raw[:-4]) ^ expected))


def flip(raw, byte, bit):
    return raw[:byte] + bytes([raw[byte] ^ (1 << bit)]) + raw[byte + 1:]


def bit_counts(encode, valid, home, rows):
    raw = encode(home, rows)
    assert valid(raw, home)
    counts = {}
    for name, indices in (("body", range(len(raw) - 4)),
                          ("checksum", range(len(raw) - 4, len(raw)))):
        trials = rejected = 0
        for byte in indices:
            for bit in range(8):
                trials += 1
                rejected += not valid(flip(raw, byte, bit), home)
        assert rejected == trials
        counts[name] = {"trials": trials, "rejected": rejected}
    return counts


def relocation(encode, valid):
    pairs = rejected = mixed = accepted = 0
    for src in HOMES:
        raw = encode(src, b"")
        assert valid(raw, src)
        mutants = [flip(raw, byte, bit) for byte in range(len(raw) - 4, len(raw))
                   for bit in range(8)]
        for dst in HOMES:
            if src != dst:
                pairs += 1
                rejected += not valid(raw, dst)
                mixed += len(mutants)
                accepted += sum(valid(m, dst) for m in mutants)
    assert rejected == pairs == 16_002
    assert mixed == 512_064
    return {"intact_wrong_home_trials": pairs, "intact_wrong_home_rejected": rejected,
            "wrong_home_plus_one_checksum_bit_trials": mixed,
            "wrong_home_plus_one_checksum_bit_accepted": accepted}


def body_relocation(rows, example_destination):
    # Work at the checksum layer, before UUID, grammar and key routing checks. A
    # single row need not be eligible under all 127 addresses; bounds hold for
    # their complete Cartesian product even without those independent checks.
    body = UUID + rows
    baseline = crc32c(body)
    syndromes = Counter()
    for byte in range(len(body)):
        for bit in range(8):
            mutated = flip(body, byte, bit)
            syndrome = baseline ^ crc32c(mutated)
            assert syndrome.bit_count() % 2 == 1
            syndromes[syndrome] += 1
    bits = sum(syndromes.values())
    accepted = trials = 0
    for src in HOMES:
        for dst in HOMES:
            if src == dst:
                continue
            delta = address_code(src) ^ address_code(dst)
            assert delta and delta.bit_count() % 2 == 0
            trials += bits
            accepted += syndromes[delta]
    assert accepted == 0
    # Also run the decoder on every physical body-bit edit for a single concrete
    # source/destination pair, protecting against a model/implementation identity mix-up.
    source = parity_folded(1, rows)
    direct_rejected = sum(
        not valid_parity(flip(source, byte, bit), example_destination)
        for byte in range(len(body)) for bit in range(8)
    )
    assert direct_rejected == bits
    return {"single_bit_syndromes_odd": bits,
            "wrong_home_plus_one_body_bit_trials_by_syndrome": trials,
            "wrong_home_plus_one_body_bit_accepted": accepted,
            "direct_checks_for_one_pair": direct_rejected,
            "direct_source": 1, "direct_destination": example_destination}


def main():
    # The same small typed row as in the 57 B shape comparison, with no expiry.
    key = b"shape001"
    val = key * 4
    rows = (int(1).to_bytes(8, "little") + u32(len(key)) + key
            + b"\x01" + u32(len(val)) + val)
    assert len(rows) == 57
    h = 0x811C9DC5
    for byte in key:
        h = ((h ^ byte) * 0x01000193) & 0xFFFFFFFF
    leaf = 64 + h % 64
    # Castagnoli's generator is divisible by x+1. For equal-length bodies the
    # affine initial/final constants cancel and a CRC difference has the parity
    # of the data difference. Reflections preserve parity. The systematic 32-bit
    # code is injective on 31-bit homes and all of its words have even parity.
    assert (0x11EDC6F41).bit_count() % 2 == 0
    assert crc32c(b"123456789") == 0xE3069283
    out = {"tested_home_ids": [1, 127], "folded_bytes_saved_per_image": 4,
           "crc32c_standard_check_123456789": f"{crc32c(b'123456789'):08x}"}
    for name, encode, valid in (("explicit", explicit, valid_explicit),
                                ("folded", folded, valid_folded),
                                ("parity_folded", parity_folded, valid_parity)):
        out[name] = {
            "single_bit_faults_at_correct_home": {
                "empty": bit_counts(encode, valid, 1, b""),
                "one_57_byte_row": bit_counts(encode, valid, leaf, rows),
            },
            "empty_home_relocation": relocation(encode, valid),
        }
    assert out["explicit"]["empty_home_relocation"]["wrong_home_plus_one_checksum_bit_accepted"] == 0
    assert out["folded"]["empty_home_relocation"]["wrong_home_plus_one_checksum_bit_accepted"] == 882
    parity = out["parity_folded"]
    assert parity["empty_home_relocation"]["wrong_home_plus_one_checksum_bit_accepted"] == 0
    parity["wrong_home_body_cartesian_checksum_layer"] = {
        "empty": body_relocation(b"", 3),
        "one_57_byte_row": body_relocation(rows, leaf),
    }
    # Codes 3 and 6 differ by 5. Two tag flips at the relocated image yield
    # exactly the genuine bytes for home 3, establishing the limit of the guarantee.
    parity_source = parity_folded(1, b"")
    at = len(parity_source) - 4
    parity_mutant = flip(flip(parity_source, at, 0), at, 2)
    assert address_code(1) ^ address_code(3) == 5
    assert parity_mutant == parity_folded(3, b"") and valid_parity(parity_mutant, 3)
    assert not valid_explicit(flip(flip(explicit(1, b""), 20, 0), 20, 2), 3)
    parity["two_tag_bit_limit"] = {
        "source_home": 1, "destination_home": 3, "tag_mask_hex_le": "05000000",
        "source_hex": parity_source.hex(), "mutated_hex": parity_mutant.hex(),
        "equals_genuine_destination_empty_encoding": True,
        "same_operation_accepted_by_explicit_address": False,
    }
    # Home 1 XOR 3 = 2. Flipping bit 1 of the first little-endian checksum byte
    # after moving home-1 data to home 3 yields the genuine encoding of empty home 3.
    before = folded(1, b"")
    after = flip(before, len(before) - 4, 1)
    previous_explicit = explicit(1, b"")
    damaged_explicit = flip(previous_explicit, len(previous_explicit) - 4, 1)
    assert before != after == folded(3, b"") and valid_folded(after, 3)
    assert not valid_folded(before, 3) and not valid_folded(after, 1)
    assert not valid_explicit(damaged_explicit, 3)
    out["concrete_pair"] = {
        "source_home": 1, "destination_home": 3, "tag_mask_hex_le": "02000000",
        "source_folded_hex": before.hex(), "mutated_folded_hex": after.hex(),
        "equals_genuine_destination_empty_encoding": True,
        "same_operation_accepted_by_explicit_address": False,
    }
    print(json.dumps(out, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
