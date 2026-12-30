#!/usr/bin/env python3
"""Reproducible offline NovyDeck icons: plugin logos and key images, rendered at 4x."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
FONT = ROOT / "novydeck-sdk/assets/DejaVuSans.ttf"
GLYPHS = Path(__file__).resolve().parent / "glyphs"
# Image name -> IconPark pictogram (tools/glyphs, rendered by make_glyphs.js).
IMAGES = {
    "pcactivity": {"refresh": "Refresh"},
    "clock": {"clock": "Time", "timer": "Timer", "stopwatch": "Stopwatch"},
    "counter": {"counter": "AddOne", "note": "Notes", "clipboard": "Copy"},
    "sysmonitor": {"cpu": "Cpu", "ram": "Memory", "gpu": "DashboardTwo", "temperature": "Thermometer"},
    "nowplaying": {"play": "Play", "next": "GoEnd", "previous": "GoStart"},
    "oledsaver": {"saver": "Moon", "saver-on": "Moon", "saver-off": "Moon"},
    "signalrgb": {"lighting": "Platte"},
    "rtssosd": {"osd": "ChartLine", "osd-on": "ChartLine", "osd-off": "ChartLine"},
    "homeassistant": {"toggle": "SwitchButton", "service": "Lightning", "state": "Dashboard", "brightness": "Brightness", "color_temp": "Thermometer", "cycle": "PlayCycle", "scene": "Magic", "scenes_folder": "FolderOpen"},
    "googleassistant": {"command": "Voice"},
    "googlehome": {"control": "Home"},
    "wallpaperengine": {"wallpaper": "Picture", "playlist": "MusicMenu", "next": "GoEnd", "profile": "User", "pause": "Pause", "play": "Play", "stop": "Square", "mute": "VolumeMute", "unmute": "VolumeNotice"},
    "weather": {"current": "SunOne", "forecast": "Cloudy"},
    "youtube": {"viewers": "PreviewOpen", "chat": "Message", "videos": "Play"},
    "emeet": {"lens": "ReverseLens", "adjust": "Brightness", "light": "Platte", "cut": "MonitorCamera", "reset": "Undo"},
    "eurotruck": {"lights": "HEADLIGHT", "signal": "TURNLEFT", "horn": "HORN", "engine": "ENGINE", "brake": "PARKBRAKE", "cruise": "CRUISE", "gear": "GEARUP", "truck": "WIPER", "trip": "MAP"},
    "nvidia": {"effect": "Microphone", "level": "Brightness", "replay": "ReplayMusic", "record": "VideoTwo", "screenshot": "ScreenshotOne", "overlay": "Layers", "stats": "ChartHistogram", "tool": "Filter"},
    "discord": {"mute": "Microphone", "deafen": "Headset", "channel": "Peoples", "leave": "PhoneOff", "volume": "VolumeNotice"},
}
ON, OFF = ("ON", (22, 128, 74)), ("OFF", (178, 30, 42))
# Key images carrying a state badge; the library never shows them.
STATES = {"osd-on": ON, "osd-off": OFF, "saver-on": ON, "saver-off": OFF}
# Dedicated hues, shared geometry and lighting. No third-party brand marks.
COLORS = {
    "pcactivity": ((43, 174, 178), (22, 75, 120)),
    "clock": ((39, 116, 220), (24, 55, 139)),
    "counter": ((41, 174, 128), (17, 98, 103)),
    "sysmonitor": ((241, 153, 62), (167, 69, 63)),
    "nowplaying": ((177, 95, 226), (89, 52, 167)),
    "oledsaver": ((70, 103, 153), (27, 36, 85)),
    "signalrgb": ((128, 79, 189), (38, 43, 112)),
    "rtssosd": ((226, 120, 58), (122, 40, 52)),
    "homeassistant": ((48, 173, 203), (30, 86, 154)),
    "googleassistant": ((223, 99, 137), (129, 50, 115)),
    "googlehome": ((76, 160, 142), (32, 83, 112)),
    "wallpaperengine": ((119, 103, 227), (42, 64, 141)),
    "weather": ((56, 152, 236), (25, 68, 138)),
    "youtube": ((226, 62, 66), (126, 26, 54)),
    "emeet": ((0, 176, 206), (10, 74, 124)),
    "nvidia": ((92, 158, 22), (26, 72, 34)),
    "eurotruck": ((214, 124, 28), (120, 46, 34)),
    "discord": ((98, 110, 236), (50, 48, 138)),
}
SCALE = 4


def tile(name, n):
    """Rounded tile in the plugin colours, n pixels wide."""
    def p(v):
        return round(v * n / 144)
    top, bottom = COLORS[name]
    image = Image.new("RGBA", (n, n))
    pixels = image.load()
    assert pixels is not None
    for y in range(n):
        t = y / max(n - 1, 1)
        color = tuple(round(top[i] * (1-t) + bottom[i] * t) for i in range(3)) + (255,)
        for x in range(n):
            pixels[x, y] = color
    mask = Image.new("L", (n, n))
    ImageDraw.Draw(mask).rounded_rectangle((p(4), p(4), n-p(4), n-p(4)), radius=p(28), fill=255)
    image.putalpha(mask)
    return image


def logo(name, size):
    n = size * SCALE
    def p(v):
        return round(v * n / 144)
    image = tile(name, n)
    d = ImageDraw.Draw(image)
    white = (255, 255, 255, 255)
    stroke = p(8)
    if name == "pcactivity":
        d.rounded_rectangle((p(27), p(40), p(117), p(102)), radius=p(10), outline=white, width=p(7))
        d.line((p(42), p(76), p(57), p(76), p(64), p(57), p(78), p(88), p(86), p(69), p(103), p(69)), fill=white, width=p(6), joint="curve")
    elif name == "clock":
        d.ellipse((p(32), p(32), p(112), p(112)), outline=white, width=stroke)
        d.line((p(72), p(47), p(72), p(73), p(89), p(85)), fill=white, width=stroke, joint="curve")
        d.ellipse((p(68), p(68), p(76), p(76)), fill=white)
    elif name == "counter":
        for y in (47, 71, 95):
            d.line((p(35), p(y), p(77), p(y)), fill=white, width=stroke)
        d.line((p(95), p(67), p(95), p(99)), fill=white, width=stroke)
        d.line((p(79), p(83), p(111), p(83)), fill=white, width=stroke)
    elif name == "sysmonitor":
        d.arc((p(31), p(30), p(113), p(112)), 185, 355, fill=white, width=stroke)
        d.line((p(72), p(78), p(96), p(51)), fill=white, width=stroke)
        d.ellipse((p(65), p(71), p(79), p(85)), fill=white)
        d.line((p(40), p(100), p(104), p(100)), fill=white, width=p(6))
    elif name == "nowplaying":
        d.ellipse((p(36), p(81), p(61), p(101)), fill=white)
        d.line((p(59), p(90), p(59), p(39), p(83), p(34)), fill=white, width=stroke, joint="curve")
        d.polygon([(p(84), p(61)), (p(84), p(99)), (p(114), p(80))], fill=white)
    elif name == "oledsaver":
        d.rounded_rectangle((p(27), p(37), p(117), p(100)), radius=p(9), outline=white, width=p(7))
        d.arc((p(62), p(47), p(95), p(82)), 50, 260, fill=white, width=p(6))
        d.line((p(58), p(110), p(86), p(110)), fill=white, width=p(6))
    elif name == "rtssosd":
        d.rounded_rectangle((p(26), p(33), p(118), p(101)), radius=p(8), outline=white, width=p(7))
        d.line((p(38), p(85), p(55), p(85), p(64), p(62), p(76), p(88), p(86), p(70), p(106), p(70)), fill=white, width=p(6), joint="curve")
        d.line((p(54), p(113), p(90), p(113)), fill=white, width=p(6))
    elif name == "homeassistant":
        d.polygon([(p(25), p(68)), (p(72), p(30)), (p(119), p(68)), (p(108), p(79)), (p(72), p(48)), (p(36), p(79))], fill=white)
        d.rounded_rectangle((p(39), p(73), p(105), p(111)), radius=p(4), fill=white)
        d.rounded_rectangle((p(65), p(83), p(82), p(111)), radius=p(3), fill=COLORS[name][1])
    elif name == "googlehome":
        d.polygon([(p(25),p(69)),(p(72),p(30)),(p(119),p(69)),(p(105),p(78)),(p(72),p(51)),(p(39),p(78))],fill=white)
        d.rounded_rectangle((p(41),p(73),p(103),p(111)),radius=p(5),outline=white,width=p(7))
        d.ellipse((p(64),p(85),p(80),p(101)),fill=white)
    elif name == "wallpaperengine":
        d.rounded_rectangle((p(26),p(33),p(118),p(101)),radius=p(7),outline=white,width=p(7))
        d.line((p(36),p(89),p(57),p(67),p(71),p(77),p(92),p(51),p(110),p(72)),fill=white,width=p(6),joint="curve")
        d.line((p(54),p(113),p(90),p(113)),fill=white,width=p(6))
    elif name == "weather":
        d.ellipse((p(76), p(31), p(110), p(65)), outline=(251, 191, 36, 255), width=p(7))
        d.ellipse((p(32), p(65), p(68), p(101)), fill=white)
        d.ellipse((p(50), p(48), p(96), p(94)), fill=white)
        d.ellipse((p(78), p(67), p(112), p(101)), fill=white)
        d.rounded_rectangle((p(46), p(78), p(98), p(101)), radius=p(8), fill=white)
    elif name == "youtube":
        # A chat bubble on air; not YouTube's own mark.
        d.rounded_rectangle((p(26), p(32), p(118), p(94)), radius=p(18), outline=white, width=stroke)
        d.polygon([(p(44), p(90)), (p(44), p(117)), (p(74), p(90))], fill=white)
        d.ellipse((p(64), p(55), p(80), p(71)), fill=white)
        d.arc((p(48), p(39), p(96), p(87)), 130, 230, fill=white, width=p(6))
        d.arc((p(48), p(39), p(96), p(87)), 310, 50, fill=white, width=p(6))
    elif name == "emeet":
        # A webcam with two lenses; not EMEET's own mark.
        d.rounded_rectangle((p(24), p(38), p(120), p(90)), radius=p(26), outline=white, width=stroke)
        for x, r in ((54, 11), (90, 11)):
            d.ellipse((p(x - r), p(64 - r), p(x + r), p(64 + r)), fill=white)
        d.line((p(72), p(90), p(72), p(108)), fill=white, width=stroke)
        d.line((p(50), p(111), p(94), p(111)), fill=white, width=stroke)
    elif name == "nvidia":
        # A replay arrow around a play sign; not NVIDIA's own mark.
        d.arc((p(30), p(30), p(114), p(114)), 300, 215, fill=white, width=stroke)
        d.polygon([(p(26), p(38)), (p(54), p(38)), (p(30), p(62))], fill=white)
        d.polygon([(p(61), p(53)), (p(61), p(91)), (p(93), p(72))], fill=white)
    elif name == "eurotruck":
        # A lorry seen from the side; not SCS Software's own mark.
        d.rounded_rectangle((p(22), p(46), p(82), p(94)), radius=p(6), fill=white)
        d.polygon([(p(88), p(58)), (p(107), p(58)), (p(122), p(77)), (p(122), p(94)), (p(88), p(94))], fill=white)
        for x in (43, 104):
            d.ellipse((p(x - 14), p(82), p(x + 14), p(110)), fill=COLORS[name][1])
            d.ellipse((p(x - 9), p(87), p(x + 9), p(105)), fill=white)
    elif name == "discord":
        # A microphone with sound on both sides; not Discord's own mark.
        d.rounded_rectangle((p(59), p(30), p(85), p(78)), radius=p(13), fill=white)
        d.arc((p(46), p(42), p(98), p(94)), 0, 180, fill=white, width=p(7))
        d.line((p(72), p(92), p(72), p(110)), fill=white, width=p(7))
        d.line((p(56), p(112), p(88), p(112)), fill=white, width=p(7))
        for x in (28, 116):
            d.line((p(x), p(56), p(x), p(80)), fill=white, width=p(7))
    else:
        d.rounded_rectangle((p(51), p(32), p(93), p(83)), radius=p(20), fill=white)
        d.arc((p(38), p(44), p(106), p(100)), 0, 180, fill=white, width=p(7))
        d.line((p(72), p(100), p(72), p(112)), fill=white, width=p(7))
        d.line((p(55), p(113), p(89), p(113)), fill=white, width=p(7))
    return image.resize((size, size), Image.Resampling.LANCZOS)


def action_icon(name, action, size):
    """One clear white pictogram on the plugin colours."""
    n = size * SCALE
    image = tile(name, n)
    # Library icons are tiny: the pictogram takes more room there.
    side = round(n * (0.74 if size <= 40 else 0.6))
    top = (n - side) // 2
    if action in STATES:
        side = round(n * 0.5)
        top = round(n * 0.13)
    glyph = Image.open(GLYPHS / f"{IMAGES[name][action]}.png").convert("RGBA").resize((side, side), Image.Resampling.LANCZOS)
    image.alpha_composite(glyph, ((n - side) // 2, top))
    if action in STATES:
        text, color = STATES[action]
        d = ImageDraw.Draw(image)
        d.rounded_rectangle((n * 0.2, n * 0.67, n * 0.8, n * 0.88), radius=n * 0.1, fill=color)
        d.text((n / 2, n * 0.775), text, font=ImageFont.truetype(str(FONT), max(8, n // 7)), anchor="mm", fill="white", stroke_width=n // 200, stroke_fill="white")
    return image.resize((size, size), Image.Resampling.LANCZOS)


def main():
    board = Image.new("RGB", (len(IMAGES) * 180, 230), "#1b1e26")
    draw = ImageDraw.Draw(board)
    font = ImageFont.truetype(str(FONT), 15)
    for col, (name, actions) in enumerate(IMAGES.items()):
        out = ROOT / "plugins" / f"com.novydeck.{name}.sdPlugin" / "images"
        out.mkdir(parents=True, exist_ok=True)
        for action in ("plugin", *actions):
            for size, suffix in ((20, "-icon"), (40, "-icon@2x"), (72, ""), (144, "@2x")):
                if action in STATES and size <= 40:
                    continue
                (logo(name, size) if action == "plugin" else action_icon(name, action, size)).save(out / f"{action}{suffix}.png", optimize=True)
        board.paste(logo(name, 144), (col * 180 + 18, 8), logo(name, 144))
        board.paste(logo(name, 28), (col * 180 + 76, 160), logo(name, 28))
        draw.text((col * 180 + 12, 200), name, font=font, fill="#e8eaf0")
    board.save(ROOT / "screenshots/logos.png", optimize=True)


if __name__ == "__main__":
    main()
