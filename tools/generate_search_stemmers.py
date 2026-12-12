"""Regenerate the pure Rust stemmers from the Search reference's Snowball revision.

This maintenance tool is never run by Cargo. Build the Snowball compiler in a
clean checkout of the pinned revision before invoking it with --source.
"""
import argparse
from pathlib import Path
import subprocess

REVISION = '4764395431c8f2a0b4fe18b816ab1fc966a45837'
LANGUAGES = ('arabic armenian basque catalan danish dutch english finnish french '
             'german greek hindi hungarian indonesian irish italian lithuanian '
             'nepali norwegian portuguese romanian russian serbian spanish '
             'swedish tamil turkish yiddish').split()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', type=Path, default=Path(__file__).resolve().parents[1]
                        / 'src/native/search/text/snowball')
    args = parser.parse_args()
    source = args.source.resolve()
    revision = subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip()
    if revision != REVISION:
        raise SystemExit(f'expected Snowball {REVISION}, found {revision}')
    subprocess.run(['git', '-C', str(source), 'diff', '--exit-code', '--',
                    'algorithms', 'compiler', 'rust/src/snowball'], check=True)
    args.output.mkdir(parents=True, exist_ok=True)
    for language in LANGUAGES:
        destination = args.output / language
        subprocess.run([str(source / 'snowball'), str(source / 'algorithms' / (language + '.sbl')),
                        '-rust', '-o', str(destination)], check=True)
        destination = destination.with_suffix('.rs')
        destination.write_text(destination.read_text().replace('use snowball::', 'use super::'))
    for name in ['among', 'snowball_env']:
        original = source / 'rust/src/snowball' / (name + '.rs')
        (args.output / original.name).write_text(original.read_text().replace('use snowball::', 'use super::'))
    (args.output / 'LICENSE').write_bytes((source / 'COPYING').read_bytes())
    (args.output / 'mod.rs').write_text(
        '// Generated algorithm modules use the Snowball 2.1.0 Rust runtime.\n'
        '#![allow(clippy::all, dead_code)]\nmod among;\nmod snowball_env;\n'
        'pub(super) use among::Among;\npub(super) use snowball_env::SnowballEnv;\n'
        + ''.join(f'pub(super) mod {language};\n' for language in LANGUAGES))
    print(f'generated {len(LANGUAGES)} Rust algorithms from Snowball {REVISION}')


if __name__ == '__main__':
    main()
