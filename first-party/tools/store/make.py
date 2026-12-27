"""Fabrique les images du magasin à partir de la vraie interface de NovyDeck.

    python tools/store/make.py --faces DOSSIER --capture COMMANDE [--only clock,weather]

1. `--faces` contient `fr` et `en`, dessinés par `render-previews DOSSIER -info '{…"language":"fr"…}'`.
2. `--capture` reçoit un fichier de scènes et lance le test `store_scenes_are_captured_from_the_real_window`
   de NovyDeck (variable NOVYDECK_STORE_SCENES).
Les réglages viennent des vraies pages des plugins (settings.js). Rien n'est redessiné ni retouché :
les images sont seulement cadrées, assemblées et légendées.
"""
import argparse
import json
import os
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

from scenes import PLUGINS, ident

ROOT = Path(__file__).resolve().parents[2]
LANGS = ("fr", "en")
SIZE = (1600, 1000)


def local(value, lang):
    """Textes (français, anglais) réduits à la langue voulue, à tous les niveaux."""
    if isinstance(value, tuple) and len(value) == 2 and all(isinstance(v, str) for v in value):
        return value[lang]
    if isinstance(value, dict):
        return {k: local(v, lang) for k, v in value.items()}
    if isinstance(value, list):
        return [local(v, lang) for v in value]
    return value


def closest(keys, action, settings=None):
    """La touche de cette action dont les réglages ressemblent le plus à ceux de la fenêtre montrée."""
    same = [k for k in keys if k["action"].endswith("." + action)]
    return max(same, key=lambda k: sum((settings or {}).get(n) == v for n, v in k["settings"].items()), default=None)


class Maker:
    def __init__(self, args):
        self.faces, self.work = Path(args.faces).resolve(), Path(args.work).resolve()
        self.out, self.font_dir = Path(args.out).resolve(), Path(args.fonts)
        self.capture, self.third = args.capture, Path(args.third).resolve() if args.third else None
        self.names = [n for n in PLUGINS if (not args.only or n in args.only.split(",")) and ("." not in n or self.third)]
        shutil.rmtree(self.work, ignore_errors=True)
        self.work.mkdir(parents=True)

    def font(self, size, bold=False):
        return ImageFont.truetype(str(self.font_dir / ("seguisb.ttf" if bold else "segoeui.ttf")), size)

    def face(self, name, lang):
        if not name:
            return None
        base, _, frame = name.partition("@")
        folder = self.faces / LANGS[lang]
        return str(folder / base / f"{int(frame):03}.png" if frame else folder / f"{base}.png")

    def source(self, name):
        return (self.third if "." in name else ROOT / "plugins") / f"{ident(name)}.sdPlugin"

    def stage(self, name):
        """Copie du plugin avec un programme vide : la fenêtre le liste, rien ne démarre."""
        source, target = self.source(name), self.work / "plugins" / f"{ident(name)}.sdPlugin"
        if not target.exists():
            shutil.copytree(source, target)
            manifest = json.loads((target / "manifest.json").read_text("utf-8"))
            program = target / (manifest.get("CodePathWin") or manifest["CodePath"])
            program.parent.mkdir(parents=True, exist_ok=True)
            program.touch()
        return str(target)

    def window(self, name, lang, out, **more):
        plugin = PLUGINS[name]
        used = [name] + [s["plugin"].removeprefix("com.novydeck.") for s in more.get("steps", []) if "plugin" in s]
        return local({"out": str(out), "lang": LANGS[lang], "profile": plugin["profile"],
                      "plugins": [self.stage(n) for n in dict.fromkeys(used)], "open": ident(name),
                      "width": SIZE[0], "height": SIZE[1], "selected": 5, **more}, lang)

    def keys(self, keys, lang, first=5):
        placed = []
        for i, key in enumerate(keys):
            entry = {"at": first + i, **key}
            entry["image"] = self.face(entry.pop("face"), lang)
            placed.append(entry)
        return placed

    def scenes(self):
        scenes, pages = [], []
        for name in self.names:
            plugin = PLUGINS[name]
            for lang in range(2):
                base = self.work / f"{name}-{LANGS[lang]}"
                keys = self.keys(plugin["keys"], lang)
                # La touche choisie est celle dont la fenêtre de réglages est montrée.
                shown = plugin["settings"][0][:2] if plugin["settings"] else (plugin["keys"][0]["action"].rsplit(".", 1)[1],)
                chosen = keys[plugin["keys"].index(closest(plugin["keys"], *shown))]["at"]
                scenes.append(self.window(name, lang, f"{base}-deck.png", keys=keys, selected=chosen))
                if plugin["film"]:
                    # Une action dont le plugin dessine lui-même la touche.
                    drawn = [k for k in plugin["keys"] if k["face"]]
                    film = [{**drawn[0], "face": f} if drawn else {**plugin["keys"][0], "title": f} for f, _ in plugin["film"][1]]
                    scenes.append(self.window(name, lang, f"{base}-film.png", keys=self.keys(film, lang), selected=0, scale=2.4))
                if plugin.get("steps"):
                    scenes.append(self.window(name, lang, f"{base}-steps.png", keys=[{"at": 5, "label": plugin["profile"]}],
                                              steps=plugin["steps"][1], block=len(plugin["steps"][1]) - 1))
                for i, (action, settings, messages, _) in enumerate(plugin["settings"]):
                    drawn = closest([k for k in plugin["keys"] if k["face"]], action, settings) or {}
                    pages.append(local({"folder": self.stage(name), "action": f"com.novydeck.{name}.{action}", "lang": LANGS[lang],
                                        "settings": settings, "messages": messages(lang) if messages else [],
                                        "face": self.face(drawn.get("face"), lang), "out": f"{base}-set{i}.png"}, lang))
        return scenes, pages

    def run(self):
        scenes, pages = self.scenes()
        (self.work / "pages.json").write_text(json.dumps(pages), "utf-8")
        subprocess.run(["node", str(ROOT / "tools/store/settings.js"), str(self.work / "pages.json")], check=True)
        # Les scènes sont indépendantes : quelques fenêtres travaillent en même temps.
        parts = [scenes[i::4] for i in range(4)]
        files = []
        for i, part in enumerate(parts):
            files.append(self.work / f"scenes{i}.json")
            files[-1].write_text(json.dumps(part), "utf-8")
        with ThreadPoolExecutor(4) as pool:
            list(pool.map(lambda item: subprocess.run([*self.capture.split(), str(item[1]), str(item[0])], check=True), enumerate(files)))
        for name in self.names:
            for lang in range(2):
                self.assemble(name, lang)

    def background(self, tint):
        """Fond sombre avec un halo de la couleur du plugin."""
        small = Image.new("RGB", (160, 100), (10, 13, 20))
        glow = Image.new("L", small.size, 0)
        ImageDraw.Draw(glow).ellipse((20, 5, 140, 95), fill=90)
        small.paste(Image.new("RGB", small.size, tint), mask=glow.filter(ImageFilter.GaussianBlur(24)))
        return small.resize(SIZE, Image.Resampling.BICUBIC)

    def settings(self, name, lang, index, title):
        """La fenêtre de réglages, posée devant NovyDeck comme sur l'écran de l'utilisateur."""
        base = self.work / f"{name}-{LANGS[lang]}"
        image = Image.open(f"{base}-deck.png").convert("RGB")
        page = Image.open(f"{base}-set{index}.png").convert("RGB")
        bar, scale = 32, 1.25
        window = Image.new("RGB", (page.width, page.height + bar), page.getpixel((2, 2)))
        window.paste(page, (0, bar))
        draw = ImageDraw.Draw(window)
        icon = Image.open(self.icon(name)).convert("RGBA").resize((16, 16), Image.Resampling.LANCZOS)
        window.paste(icon, (10, 8), icon)
        while draw.textlength(title, font=self.font(12)) > window.width - 170:
            title = title.rstrip("…")[:-1].rstrip() + "…"
        draw.text((34, 7), title, font=self.font(12), fill=(240, 240, 240))
        x = window.width
        draw.line((x - 28, 12, x - 19, 21), fill=(230, 230, 230))
        draw.line((x - 19, 12, x - 28, 21), fill=(230, 230, 230))
        draw.rectangle((x - 74, 12, x - 65, 21), outline=(230, 230, 230))
        draw.line((x - 120, 16, x - 111, 16), fill=(230, 230, 230))
        window = window.resize((round(window.width * scale), round(window.height * scale)), Image.Resampling.LANCZOS)
        mask = Image.new("L", window.size, 0)
        ImageDraw.Draw(mask).rounded_rectangle((0, 0, window.width - 1, window.height - 1), 10, fill=255)
        at = ((SIZE[0] - window.width) // 2, (SIZE[1] - window.height) // 2)
        shade = Image.new("L", SIZE, 0)
        ImageDraw.Draw(shade).rounded_rectangle((at[0], at[1] + 12, at[0] + window.width, at[1] + window.height + 16), 14, fill=170)
        image.paste((0, 0, 0), mask=shade.filter(ImageFilter.GaussianBlur(26)))
        image.paste(window, at, mask)
        return image

    def icon(self, name):
        return self.source(name) / "images" / "plugin@2x.png"

    def film(self, name, lang):
        """Les touches du deck, l'une après l'autre, telles que la fenêtre les affiche."""
        plugin, base = PLUGINS[name], self.work / f"{name}-{LANGS[lang]}-film"
        shot = Image.open(f"{base}.png").convert("RGB")
        rects = {r[0]: r[1:] for r in json.loads(Path(f"{base}.json").read_text())}
        frames = plugin["film"][1]
        image, gap = self.background(plugin["tint"]), 64
        side = min(380, (SIZE[0] - 160 - gap * (len(frames) - 1)) // len(frames))
        left = (SIZE[0] - side * len(frames) - gap * (len(frames) - 1)) // 2
        top, draw = (SIZE[1] - side) // 2 - 30, ImageDraw.Draw(image)
        for i, (_, label) in enumerate(frames):
            box = [v * 2.4 for v in rects[5 + i]]
            tile = shot.crop(tuple(round(v) for v in box)).resize((side, side), Image.Resampling.LANCZOS)
            if "." in name:  # Pour la bannière : l'écran de la touche, sans son contour.
                inset = (box[2] - box[0]) * 0.09
                screen = shot.crop((round(box[0] + inset), round(box[1] + inset), round(box[2] - inset), round(box[3] - inset * 0.45)))
                screen.resize((480, 480), Image.Resampling.LANCZOS).save(self.work / f"{name}-{i}.png")
            mask = Image.new("L", (side * 2, side * 2), 0)
            ImageDraw.Draw(mask).rounded_rectangle((0, 0, side * 2 - 1, side * 2 - 1), side * 0.24, fill=255)
            x = left + i * (side + gap)
            shade = Image.new("L", SIZE, 0)
            ImageDraw.Draw(shade).rounded_rectangle((x, top + 14, x + side, top + side + 18), side // 8, fill=150)
            image.paste((0, 0, 0), mask=shade.filter(ImageFilter.GaussianBlur(22)))
            image.paste(tile, (x, top), mask.resize((side, side), Image.Resampling.LANCZOS))
            draw.text((x + side / 2, top + side + 34), label[lang], font=self.font(28, True), fill=(236, 240, 248), anchor="ma")
            if i and len(plugin["film"]) == 2:
                cx, cy = x - gap / 2, top + side / 2
                draw.line((cx - 7, cy - 13, cx + 7, cy, cx - 7, cy + 13), fill=(150, 160, 180), width=5, joint="curve")
        return image

    def assemble(self, name, lang):
        plugin, base = PLUGINS[name], self.work / f"{name}-{LANGS[lang]}"
        if plugin["settings"]:
            words, local_names = (json.loads((self.source(name) / file).read_text("utf-8")) for file in ("manifest.json", "fr.json"))
        images = [("deck", Image.open(f"{base}-deck.png").convert("RGB"))]
        if plugin["film"]:
            images.append(("film", self.film(name, lang)))
        for i, (action, *_) in enumerate(plugin["settings"]):
            uuid = f"com.novydeck.{name}.{action}"
            label = local_names[uuid]["Name"] if lang == 0 else next(a["Name"] for a in words["Actions"] if a["UUID"] == uuid)
            title = f"{('Réglages', 'Settings')[lang]} — {words['Name']} · {label}"
            images.append((f"settings{i + 1 if i else ''}", self.settings(name, lang, i, title)))
        if plugin.get("steps"):
            images.append(("steps", Image.open(f"{base}-steps.png").convert("RGB")))
        folder = self.out / name / LANGS[lang]
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        for label, image in images:
            image.save(folder / f"{label}.jpg", quality=88, optimize=True, subsampling=0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--faces", required=True)
    parser.add_argument("--capture", required=True, help="commande appelée avec le fichier de scènes et un numéro")
    parser.add_argument("--fonts", default=os.path.join(os.environ.get("WINDIR", "C:/Windows"), "Fonts"))
    parser.add_argument("--work", default="store-work")
    parser.add_argument("--out", default=str(ROOT / "screenshots"))
    parser.add_argument("--third", help="dossier contenant les .sdPlugin des autres auteurs")
    parser.add_argument("--only")
    Maker(parser.parse_args()).run()
