#!/usr/bin/env python3
"""Freeze the cache artifact identity without changing the completed private audit."""
import fetch_artifact

CACHE = {
    'run_id': 48822051283, 'artifact_id': 16550469184,
    'artifact_name': 'public-cache-full-feature-lifecycle',
    'head_sha': '8296a96a765ca69299c813faebf34803cc509bbe',
    'head_branch': 'research/pr158-session-d-cache-study-20261211',
    'archive_bytes': 147954394,
    'archive_sha256': '88cb4354d19060352ec12dee69d09eb595194b166c62ca5b3561fb5d15cea6b6',
}

if __name__ == '__main__':
    fetch_artifact.CASES = {'cache': CACHE}
    raise SystemExit(fetch_artifact.main())
