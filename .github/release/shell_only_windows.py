"""Turn a tested Windows player package into the release's shell-only package.

The Windows workflow packages and tests the player with the visual-novel-template sample
game. The release ships the shell only, so this removes game/ and the sample game's window
icon (icon.png) and regenerates SHA256SUMS.txt (same format as the workflow: "<sha256>  <path>",
sorted by path, forward slashes). licenses/ never describes the game, so it stays as it is.
Usage: python3 -I shell_only_windows.py <package folder>
"""

import hashlib
import shutil
import sys
from pathlib import Path


def main() -> None:
    pkg = Path(sys.argv[1])
    shutil.rmtree(pkg / 'game', ignore_errors=True)
    (pkg / 'icon.png').unlink(missing_ok=True)
    lines = []
    for f in pkg.rglob('*'):
        if f.is_file() and f.name != 'SHA256SUMS.txt':
            rel = f.relative_to(pkg).as_posix()
            lines.append((rel, hashlib.sha256(f.read_bytes()).hexdigest()))
    lines.sort()
    (pkg / 'SHA256SUMS.txt').write_text(''.join(f'{d}  {r}\n' for r, d in lines), encoding='utf-8')
    print(f'{pkg.name}: shell only, {len(lines)} files listed')


if __name__ == '__main__':
    main()
