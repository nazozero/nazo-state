#!/usr/bin/env python3
"""Translate the accepted compact witness into a shared Rust constant."""
import hashlib
import json
from pathlib import Path

base = Path(__file__).resolve().parent
candidate = base / 'rank-two-vacancy-candidate.json'
data = json.loads(candidate.read_text())
assert data['model'] == 'm4_u4_rank_equivariant_no_origin_two_vacancy_transfers'
rows = data['selected_normalized_exact_states']
text = ('// Generated from rank-two-vacancy-candidate.json; candidate SHA256 '
        + hashlib.sha256(candidate.read_bytes()).hexdigest() + '\n')
text += 'const VACANCY_ONLY: bool = true;\n'
text += f'static FAMILY: [[i8; 4]; {len(rows)}] = [\n'
text += ''.join('    [' + ', '.join(map(str, a)) + '],\n' for a in rows)
text += '];\n'
(base / 'rank_two_family.rs').write_text(text)
