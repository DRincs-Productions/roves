"""Completes the licenses folder of a Roves player package.

The workflows copy the license texts (Roves, CEF, Chromium's third-party notices, the Metal
Mania font) into the package's licenses folder (Windows and Linux: licenses/, macOS:
Contents/Resources/licenses/). This script adds:

- rust-dependencies.txt: every crate compiled into the player with its license
  (`cargo tree -e normal`, for the package's target and features);
- README.txt: which software the package contains and which file holds each license.

Usage: write_licenses.py --crate <player crate dir> --target <rust target> --out <licenses dir>
         --platform "Windows x64" [--steam] [--crlf]
The version comes from GITHUB_REF_NAME (a vX.Y.Z tag) and the commit from GITHUB_SHA.
"""

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

# File name -> what it covers, in the order README.txt lists them.
KNOWN = [
    ('Roves-LICENSE.txt', 'Roves, the player'),
    ('CEF-LICENSE.txt', 'Chromium Embedded Framework (CEF), the web engine'),
    ('CEF-CREDITS.html', 'Chromium and its third-party components (open it in a browser)'),
    ('MetalMania-OFL.txt', 'Metal Mania font, used by the startup screen (SIL Open Font License 1.1)'),
    ('rust-dependencies.txt', 'the Rust crates compiled into the player, each with its license'),
]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument('--crate', required=True, type=Path)
    parser.add_argument('--target', required=True)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--platform', required=True)
    parser.add_argument('--steam', action='store_true')
    parser.add_argument('--crlf', action='store_true')
    args = parser.parse_args()
    newline = '\r\n' if args.crlf else '\n'
    args.out.mkdir(parents=True, exist_ok=True)

    command = ['cargo', 'tree', '--locked', '--target', args.target, '-e', 'normal',
               '--prefix', 'none', '--format', '{p} {l}']
    if args.steam:
        command += ['--features', 'steam']
    tree = subprocess.run(command, cwd=args.crate, capture_output=True, text=True)
    if tree.returncode != 0:
        print(f'::error::cargo tree failed: {tree.stderr.strip()[-500:]}')
        return 1
    crates = sorted({re.sub(r' \(\*\)$', '', line).strip() for line in tree.stdout.splitlines() if line.strip()})
    (args.out / 'rust-dependencies.txt').write_text(newline.join(crates) + newline, encoding='utf-8', newline='')

    ref = os.environ.get('GITHUB_REF_NAME', '')
    version = ref if re.fullmatch(r'v\d+\.\d+\.\d+', ref) else 'development build'
    sha = os.environ.get('GITHUB_SHA', '')
    present = {p.name for p in args.out.iterdir() if p.is_file()}
    missing = [name for name, _ in KNOWN if name not in present]
    if missing:
        print(f'::error::{args.out} lacks {", ".join(missing)}')
        return 1
    lines = [
        f'Roves player {version} ({args.platform})',
        'https://github.com/DRincs-Productions/roves' + (f' (commit {sha})' if sha else ''),
        '',
        'This game runs on the Roves player, built on the Chromium Embedded Framework (CEF),',
        'SDL3 and wgpu. The licenses of the software in this package are in this folder:',
        '',
    ]
    width = max(len(name) for name, _ in KNOWN)
    lines += [f'  {name.ljust(width)}  {what}' for name, what in KNOWN]
    if args.steam:
        library = {'Windows': 'steam_api64.dll', 'macOS': 'libsteam_api.dylib'}.get(
            args.platform.split()[0], 'libsteam_api.so')
        lines += [
            '',
            f'Steam: {library}, next to the player, is the Steamworks SDK redistributable by',
            "Valve Corporation, distributed under Valve's Steamworks SDK terms.",
        ]
    lines += [
        '',
        "The game itself (the game folder) is the work of its developer, under the developer's",
        'own terms.',
    ]
    (args.out / 'README.txt').write_text(newline.join(lines) + newline, encoding='utf-8', newline='')
    print(f'::notice::{args.out}: README.txt and rust-dependencies.txt ({len(crates)} crates, Roves {version})')
    return 0


if __name__ == '__main__':
    sys.exit(main())
