"""Recopie dans le catalogue l'adresse et l'empreinte des archives d'une version publiée.

    python first-party/tools/store/release.py first-party-v1.7.0

Un plugin change seulement si l'archive que le catalogue propose n'est plus de la version qu'il
annonce. Au moindre écart, rien n'est écrit. Le catalogue doit ensuite être signé.
"""
import hashlib
import io
import json
import sys
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PATH = ROOT / "registry.json"


def archive(url, name):
    """Version et empreinte d'une archive en ligne."""
    with urllib.request.urlopen(url, timeout=60) as answer:
        data = answer.read()
    with zipfile.ZipFile(io.BytesIO(data)) as files:
        manifest = json.loads(files.read(f"{name}.sdPlugin/manifest.json").decode("utf-8-sig"))
    return manifest["Version"], hashlib.sha256(data).hexdigest()


def update(entry, tag):
    name, wanted = entry["id"], entry["version"]
    code = json.loads((ROOT / "first-party/plugins" / f"{name}.sdPlugin/manifest.json").read_text("utf-8"))["Version"]
    if code != wanted:
        raise SystemExit(f"{name} : le catalogue annonce {wanted}, le code est en {code}")
    # Un nouveau plugin attend sa première empreinte, remplie de zéros.
    first = entry["sha256"] == "0" * 64
    if not first and archive(entry["download"], name)[0] == wanted:
        return None
    url = f"https://github.com/HatiFlash/novydeck-plugins/releases/download/{tag}/{name}.streamDeckPlugin"
    version, digest = archive(url, name)
    if version != wanted:
        raise SystemExit(f"{name} : le catalogue annonce {wanted}, l'archive publiée est en {version}")
    entry["download"], entry["sha256"] = url, digest
    return f"{name} {version}"


if __name__ == "__main__":
    registry = json.loads(PATH.read_text("utf-8"))
    own = [entry for entry in registry["plugins"] if entry["id"].startswith("com.novydeck.")]
    with ThreadPoolExecutor(4) as pool:
        done = [line for line in pool.map(lambda entry: update(entry, sys.argv[1]), own) if line]
    PATH.write_text(json.dumps(registry, ensure_ascii=False, indent=2) + "\n", "utf-8", newline="\n")
    print("\n".join(done) or "Rien à changer")
