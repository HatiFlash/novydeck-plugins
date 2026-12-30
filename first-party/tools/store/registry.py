"""Range les images fabriquées dans `screenshots/` et met à jour le catalogue.

    python tools/store/registry.py DOSSIER_DES_IMAGES FACES_AGRANDIES [clock,weather]

Le dossier contient `<plugin>/<fr|en>/*.jpg` (make.py) et `<plugin>/banner.jpg` (banners.js) ;
les faces donnent l'image de chaque action. Le catalogue doit ensuite être signé.
"""
import json
import shutil
import sys
from pathlib import Path

from PIL import Image, ImageDraw

from scenes import PLUGINS, ident

ROOT = Path(__file__).resolve().parents[2]
URL = "https://raw.githubusercontent.com/HatiFlash/novydeck-plugins/main/first-party/screenshots"
images, faces = Path(sys.argv[1]), Path(sys.argv[2])
only = sys.argv[3].split(",") if len(sys.argv) > 3 else list(PLUGINS)
# Face montrée pour une action absente de la scène principale.
FACES = {"homeassistant.state": "state-sensor", "wallpaperengine.stop": "wallpaper-stop", "eurotruck.gear": "truck-up"}


def captions(plugin, lang):
    """Légendes par nom de fichier."""
    found = {"deck": plugin["deck"]}
    if plugin["film"]:
        found["film"] = plugin["film"][0]
    for i, setting in enumerate(plugin["settings"]):
        found[f"settings{i + 1 if i else ''}"] = setting[3]
    if plugin.get("steps"):
        found["steps"] = plugin["steps"][0]
    if plugin.get("screen"):
        found["screen"] = plugin["screen"]
    return {name: text[lang] for name, text in found.items()}


path = ROOT.parent / "registry.json"
registry = json.loads(path.read_text("utf-8"))
entries = {entry["id"]: entry for entry in registry["plugins"]}
for name, plugin in ((n, PLUGINS[n]) for n in only):
    entry, target = entries[ident(name)], ROOT / "screenshots" / name
    (target / "actions").mkdir(parents=True, exist_ok=True)
    shutil.copy2(images / name / "banner.jpg", target / "banner.jpg")
    entry["banner"] = f"{URL}/{name}/banner.jpg"
    for lang, code in enumerate(("fr", "en")):
        suffix, texts = "_fr" if code == "fr" else "", captions(plugin, lang)
        order = [n for n in ("deck", "film", "screen", "settings", "settings2", "steps") if n in texts]
        folder = target / code
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir()
        for shot in order:
            shutil.copy2(images / name / code / f"{shot}.jpg", folder / f"{shot}.jpg")
        entry[f"screenshots{suffix}"] = [f"{URL}/{name}/{code}/{shot}.jpg" for shot in order]
        entry[f"captions{suffix}"] = [texts[shot] for shot in order]
    if "." in name:
        continue
    # Chaque action est illustrée par sa vraie touche.
    manifest = json.loads((ROOT / "plugins" / f"{ident(name)}.sdPlugin" / "manifest.json").read_text("utf-8"))
    entry["version"] = manifest["Version"]
    shown = {}
    for key in plugin["keys"]:
        shown.setdefault(key["action"].removeprefix(ident(name) + "."), key["face"])
    for action, listed in zip(manifest["Actions"], entry["actions"], strict=True):
        if action["Name"] != listed["name"]:
            raise SystemExit(f"{name} : {action['Name']} ≠ {listed['name']}")
        short = action["UUID"].removeprefix(ident(name) + ".")
        face = shown.get(short) or FACES.get(f"{name}.{short}")
        if not face:
            continue
        slug = listed["icon"].rsplit("/", 1)[1]
        tile = Image.open(faces / f"{face}.png").convert("RGBA").resize((256, 256), Image.Resampling.LANCZOS)
        mask = Image.new("L", (1024, 1024), 0)
        ImageDraw.Draw(mask).rounded_rectangle((0, 0, 1023, 1023), 205, fill=255)
        tile.putalpha(mask.resize(tile.size, Image.Resampling.LANCZOS))
        tile.save(target / "actions" / slug, optimize=True)
path.write_text(json.dumps(registry, ensure_ascii=False, indent=2) + "\n", "utf-8")
