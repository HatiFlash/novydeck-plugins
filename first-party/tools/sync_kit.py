#!/usr/bin/env python3
"""Recopie l'habillage commun des réglages (first-party/kit) dans chaque plugin qui a une page de réglages.

    python tools/sync_kit.py           recopie
    python tools/sync_kit.py --check   échoue si une copie a changé
"""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def stale():
    for page in sorted(ROOT.glob("plugins/*/inspector.html")):
        for name in ("inspector.css", "inspector.js"):
            wanted, copy = (ROOT / "kit" / name).read_bytes(), page.parent / name
            if not copy.is_file() or copy.read_bytes() != wanted:
                yield copy, wanted


if __name__ == "__main__":
    different = list(stale())
    if "--check" in sys.argv:
        for copy, _ in different:
            print(f"À recopier : {copy.relative_to(ROOT)}")
        sys.exit(bool(different))
    for copy, wanted in different:
        copy.write_bytes(wanted)
        print(copy.relative_to(ROOT))
