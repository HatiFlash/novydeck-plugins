"""Ce que montre la fiche de chaque plugin : touches, réglages, animation et enchaînements.

Chaque texte est un couple (français, anglais). Les images des touches sont celles que le plugin
dessine lui-même (render-previews) ; la fenêtre est celle de NovyDeck.
"""

N = "com.novydeck."


def key(plugin, action, face=None, settings=None, **more):
    """Une touche : `face` est une image de render-previews, ou « nom@12 » pour la 12e image du film."""
    return {"plugin": N + plugin, "action": f"{N}{plugin}.{action}", "face": face,
            "settings": settings or {}, **more}


def ident(name):
    """Identifiant complet ; les plugins d'autres auteurs sont nommés en entier."""
    return name if "." in name else N + name


def other(plugin, action, title):
    """Touche d'un plugin d'un autre auteur : son image de fond et le texte qu'il envoie."""
    return {"plugin": plugin, "action": action, "face": None, "settings": {}, "title": title}


def truck(keys):
    return {"type": "truck", "game": "Euro Truck Simulator 2", "read": True, "own": None, "keys": keys}


def do(plugin, action, settings):
    return {"plugin": N + plugin, "action": f"{N}{plugin}.{action}", "settings": settings}


def wait(ms):
    return {"type": "delay", "ms": ms}


MONITORS = [{"index": 0, "name": r"\\.\DISPLAY1", "width": 2560, "height": 1440, "x": 0, "y": 0, "primary": True},
            {"index": 1, "name": r"\\.\DISPLAY2", "width": 1920, "height": 1080, "x": 2560, "y": 0, "primary": False}]
SECOND = [{"name": r"\\.\DISPLAY2", "index": 1, "x": 2560, "y": 0, "w": 1920, "h": 1080}]
ENTITIES = [("light.salon", ("Lampe du salon", "Living room lamp"), "light", "on", ""),
            ("switch.tv", ("Prise télé", "TV plug"), "switch", "off", ""),
            ("sensor.temp", ("Température du salon", "Living room temperature"), "sensor", "21.5", "°C"),
            ("scene.cinema", ("Cinéma", "Cinema"), "scene", "", "")]


def home_assistant(lang):
    return [{"type": "status", "connected": True, "hasToken": True, "code": "connected",
             "url": "http://homeassistant.local:8123"},
            {"type": "list", "status": "ok", "entities": [
                {"id": i, "name": name[lang], "domain": domain, "state": state, "unit": unit, "brightness": 153}
                for i, name, domain, state, unit in ENTITIES]},
            {"type": "groups", "groups": []}]


def google_home(lang):
    names = [("Lampe du salon", "Living room lamp"), ("Ventilateur", "Fan"), ("Bandeau LED", "LED strip")]
    return [{"type": "status", "connected": True}, {"type": "homes", "homes": [
        {"id": "h", "name": ("Maison", "Home")[lang],
         "rooms": [{"id": "r", "name": ("Salon", "Living room")[lang]}, {"id": "c", "name": ("Chambre", "Bedroom")[lang]}],
         "devices": [{"id": str(i), "name": name[lang]} for i, name in enumerate(names)]}]}]


CAMERA = {"type": "camera", "name": "EMEET SmartCam C60E 4K Dual", "level": {"min": 2300, "max": 7500, "normal": 5000, "canAuto": True}}
BROADCAST = {"type": "broadcast", "on": True}
OVERLAY = {"type": "overlay", "on": True, "keys": [18, 121]}
DISCORD = {"type": "link", "state": "on", "text": "Alex"}


def servers(lang):
    return [DISCORD, {"type": "guilds", "items": [{"id": "10", "name": ("Les Copains", "The Crew")[lang]}]},
            {"type": "channels", "guild": "10", "items": [{"id": "1", "name": ("général", "general")[lang], "voice": False},
             {"id": "2", "name": ("Salon vocal", "Voice room")[lang], "voice": True}]}]


CITY = {"locationMode": "city", "city": "Paris", "unit": "c", "showCity": True, "refreshMinutes": 15}
NIGHT = {"mode": "on", "look": "night"}
HELLO = ("Merci d'être là !", "Thanks for being here!")

PLUGINS = {
    "com.barraider.stopwatch": {
        "tint": (90, 120, 160), "profile": ("Bureau", "Desk"), "settings": [],
        "keys": [other("com.barraider.stopwatch", "com.barraider.stopwatch", "00:04:12")],
        "deck": ("Le temps écoulé sur une touche (valeur d'exemple)", "The elapsed time on a key (sample value)"),
        "film": (("Un appui démarre le chronomètre, le suivant le met en pause", "One press starts the stopwatch, the next one pauses it"),
                 [("00:00:00", ("Prêt", "Ready")), ("00:04:12", ("En cours", "Running")), ("01:12:36", ("En pause", "Paused"))]),
    },
    "clock": {
        "tint": (74, 138, 222), "profile": ("Bureau", "Desk"),
        "keys": [key("clock", "clock", "clock"), key("clock", "clock", "clock-date", {"showDate": True}),
                 key("clock", "timer", "timer"), key("clock", "timer", "timer-end", {"seconds": 60}),
                 key("clock", "stopwatch", "stopwatch")],
        "deck": ("Horloge, date, minuteur et chronomètre sur vos touches", "Clock, date, timer and stopwatch on your keys"),
        "settings": [("timer", {"seconds": 1500}, None, ("Une durée en un clic, ou à la seconde près", "A duration in one click, or to the second")),
                     ("clock", {"showDate": True}, None, ("Format 24 h ou 12 h, avec ou sans la date", "24 or 12-hour format, with or without the date"))],
        "film": (("L'anneau se vide, passe à l'orange, puis la touche sonne", "The ring drains, turns orange, then the key rings"),
                 [("timer", ("En cours", "Running")), ("timer-end", ("Bientôt fini", "Almost done")), ("alarm@5", ("Terminé", "Finished"))]),
    },
    "counter": {
        "tint": (62, 176, 138), "profile": ("Bureau", "Desk"),
        "keys": [key("counter", "counter", "counter"), key("counter", "note", "note"), key("counter", "clipboard", "clipboard")],
        "deck": ("Compteur, note rapide et presse-papiers", "Counter, quick note and clipboard"),
        "settings": [("counter", {"step": 1, "value": 42}, None, ("Choisissez le pas et la valeur de départ", "Choose the step and the starting value")),
                     ("note", {"text": ("Bonjour, je reviens vers vous demain", "Hello, I will get back to you tomorrow")}, None, ("Écrivez la note que la touche copiera", "Write the note the key will copy"))],
        "film": (("Le nombre roule vers sa nouvelle valeur ; une coche confirme la copie", "The number rolls to its new value; a check mark confirms the copy"),
                 [("counter@0", ("Avant", "Before")), ("counter@5", ("À l'appui", "On press")), ("counter", ("Après", "After")), ("note@9", ("Note copiée", "Note copied"))]),
    },
    "sysmonitor": {
        "tint": (232, 150, 84), "profile": ("Bureau", "Desk"),
        "keys": [key("sysmonitor", "cpu", "cpu"), key("sysmonitor", "ram", "ram"), key("sysmonitor", "gpu", "gpu"),
                 key("sysmonitor", "temperature", "temperature")],
        "deck": ("Processeur, mémoire, GPU et températures en direct (valeurs d'exemple)", "Live CPU, memory, GPU and temperatures (sample values)"),
        "settings": [],
        "film": (("La jauge glisse d'une mesure à l'autre et vire au rouge en forte charge", "The gauge glides between readings and turns red under heavy load"),
                 [("gpu@0", ("Charge normale", "Normal load")), ("gpu@50", ("En hausse", "Rising")), ("gpu-hot", ("Forte charge", "Heavy load"))]),
    },
    "nowplaying": {
        "tint": (164, 96, 220), "profile": ("Musique", "Music"),
        "keys": [key("nowplaying", "previous", "previous"), key("nowplaying", "play", "nowplaying"), key("nowplaying", "next", "next")],
        "deck": ("Pochette, titre et avancée du morceau sur une touche", "Cover, title and progress on a single key"),
        "settings": [],
        "film": (("L'égaliseur bouge avec la musique ; la pochette suivante arrive en fondu", "The equalizer moves with the music; the next cover fades in"),
                 [("nowplaying", ("En lecture", "Playing")), ("nowplaying-paused", ("En pause", "Paused")), ("nowplaying-change@5", ("Morceau suivant", "Next track")), ("nowplaying-change", ("En lecture", "Playing"))]),
    },
    "oledsaver": {
        "tint": (92, 116, 210), "profile": ("Cinéma", "Cinema"),
        "keys": [key("oledsaver", "saver", "saver-off", {"monitors": SECOND}), key("oledsaver", "saver", "saver-on", {"monitors": SECOND, "look": "night"})],
        "deck": ("Une touche pour masquer l'écran, une autre déjà plongée dans la nuit", "One key to cover the screen, another already deep into the night"),
        "settings": [("saver", {"mode": "toggle", "look": "night", "monitors": SECOND}, lambda lang: [{"monitors": MONITORS}], ("Cliquez sur les écrans à masquer, puis choisissez l'ambiance", "Click the screens to cover, then choose the look"))],
        "film": (("L'écran s'éteint comme un vieux téléviseur, puis la lune se lève", "The screen switches off like an old TV, then the moon rises"),
                 [("saver-off", ("Au repos", "Idle")), ("saver-to-night@7", ("À l'appui", "On press")), ("saver-to-night@13", ("La lune se lève", "The moon rises")), ("saver-on", ("Écran masqué", "Screen covered"))]),
        "screen": ("À l'écran : la fermeture, puis la nuit étoilée ou une heure discrète", "On screen: the closing effect, then a starry night or a quiet clock"),
        "steps": (("Mode cinéma : lumières éteintes, puis écran noir", "Cinema mode: lights off, then a black screen"),
                  [do("signalrgb", "lighting", {"mode": "off"}), wait(500), do("oledsaver", "saver", {"mode": "on"})]),
    },
    "rtssosd": {
        "tint": (226, 112, 70), "profile": ("Jeu", "Gaming"),
        "keys": [key("rtssosd", "osd", "osd-on", {"mode": "toggle"}, state=1), key("rtssosd", "osd", "osd-off", {"mode": "off"})],
        "deck": ("La touche suit l'état réel de l'overlay", "The key follows the real overlay state"),
        "settings": [("osd", {"mode": "toggle"}, lambda lang: [{"status": "ready"}], ("Basculer, afficher ou masquer", "Toggle, show or hide"))],
        "film": (("La courbe se trace quand l'overlay s'affiche", "The curve draws itself when the overlay appears"),
                 [("osd-off", ("Masqué", "Hidden")), ("osd-on@6", ("À l'appui", "On press")), ("osd-on", ("Affiché", "Shown"))]),
        "steps": (("Prêt à jouer : overlay affiché et musique en pause", "Ready to play: overlay shown and music paused"),
                  [do("rtssosd", "osd", {"mode": "on"}), wait(300), do("nowplaying", "play", {})]),
    },
    "signalrgb": {
        "tint": (150, 92, 224), "profile": ("Jeu", "Gaming"),
        "keys": [key("signalrgb", "lighting", "lights-on", {"mode": "on"}), key("signalrgb", "lighting", "lights-off", {"mode": "off"})],
        "deck": ("Une touche pour allumer, une autre pour tout éteindre", "One key to turn everything on, another to turn it off"),
        "settings": [("lighting", {"mode": "on"}, None, ("Choisissez ce que fait la touche", "Choose what the key does"))],
        "film": (("La roue s'élance à l'allumage et perd ses couleurs à l'extinction", "The wheel spins up when turned on and loses its colors when turned off"),
                 [("lights-off", ("Éteint", "Off")), ("lights-on@4", ("À l'appui", "On press")), ("lights-on", ("Allumé", "On"))]),
        "steps": (("Bonne nuit : lumières et écran d'une seule touche", "Good night: lights and screen with a single key"),
                  [do("signalrgb", "lighting", {"mode": "off"}), wait(500), do("oledsaver", "saver", NIGHT)]),
    },
    "homeassistant": {
        "tint": (54, 168, 214), "profile": ("Maison", "Home"),
        "keys": [key("homeassistant", "toggle", None, {"entity": "light.salon"}, state=1),
                 key("homeassistant", "brightness", None, {"entity": "light.salon", "direction": "up"}, title="60 %"),
                 key("homeassistant", "color_temp", None, {"entity": "light.salon", "direction": "up"}, title="4000 K"),
                 key("homeassistant", "state", "state-sensor", {"entity": "sensor.temp"}),
                 key("homeassistant", "scene", None, {"entity": "scene.cinema"})],
        "deck": ("Lumières, scènes et capteurs de votre maison", "Lights, scenes and sensors for your home"),
        "settings": [("toggle", {"entity": "light.salon", "refresh": 10}, home_assistant, ("Chaque appareil avec son icône et son état, et une recherche", "Every device with its icon and state, and a search")),
                     ("brightness", {"entity": "light.salon", "direction": "up", "step": 5}, home_assistant, ("Réglez le pas de luminosité", "Set the brightness step"))],
        "film": (("L'état arrive en direct de votre serveur, sans rafraîchir", "States arrive live from your server, with no refresh"),
                 [("state-off", ("Éteinte", "Off")), ("state-on", ("Allumée", "On")), ("state-sensor", ("Capteur", "Sensor")), ("state-level", ("Niveau", "Level"))], "sans ordre"),
        "steps": (("Soirée film : scène Cinéma, puis écran masqué", "Movie night: Cinema scene, then a covered screen"),
                  [do("homeassistant", "scene", {"entity": "scene.cinema"}), wait(500), do("oledsaver", "saver", {"mode": "on"})]),
    },
    "googleassistant": {
        "tint": (66, 133, 244), "profile": ("Maison", "Home"),
        "keys": [key("googleassistant", "command", "assistant", {"phrase": ("Allume le salon", "Turn on the lounge")}),
                 key("googleassistant", "command", "assistant-music", {"phrase": ("Mets du jazz", "Play some jazz")}),
                 key("googleassistant", "command", "assistant-heat", {"phrase": ("Chauffe à 20 degrés", "Heat to 20 degrees")})],
        "deck": ("Chaque touche envoie sa propre phrase", "Each key sends its own phrase"),
        "settings": [("command", {"phrase": ("Allume le salon", "Turn on the lounge"), "language": ("fr-FR", "en-US")}, lambda lang: [{"type": "status", "connected": True}], ("Écrivez la phrase, puis testez-la", "Write the phrase, then test it"))],
        "film": (("Les points dansent pendant l'envoi, puis une coche apparaît", "The dots dance while sending, then a check mark appears"),
                 [("assistant", ("Au repos", "Idle")), ("assistant-send@11", ("Envoi", "Sending")), ("assistant-send@42", ("Envoyée", "Sent"))]),
        "steps": (("Une phrase suivie d'une autre action", "A phrase followed by another action"),
                  [do("googleassistant", "command", {"phrase": ("Éteins le salon", "Turn off the lounge"), "language": ("fr-FR", "en-US")}), wait(1000), do("oledsaver", "saver", {"mode": "on"})]),
    },
    "googlehome": {
        "tint": (240, 178, 66), "profile": ("Maison", "Home"),
        "keys": [key("googlehome", "control", "house-on", {"home": "h", "scope": "room", "target": "r", "mode": "toggle"}, state=1),
                 key("googlehome", "control", "house-off", {"home": "h", "scope": "room", "target": "c", "mode": "toggle"})],
        "deck": ("La fenêtre s'éclaire quand la lumière est allumée", "The window glows when the light is on"),
        "settings": [("control", {"home": "h", "scope": "room", "target": "r", "mode": "toggle"}, google_home, ("Un appareil, une pièce ou plusieurs appareils", "One device, a room or several devices"))],
        "film": (("De l'appui à la confirmation : la maison suit la lumière", "From press to confirmation: the house follows the light"),
                 [("house-off", ("Éteinte", "Off")), ("house-busy", ("Commande en cours", "Command in progress")), ("house-on@8", ("Confirmée", "Confirmed")), ("house-on", ("Allumée", "On"))]),
        "steps": (("Extinction de la pièce, puis de l'écran", "Turn off the room, then the screen"),
                  [do("googlehome", "control", {"home": "h", "scope": "room", "target": "r", "mode": "off"}), wait(500), do("oledsaver", "saver", {"mode": "on"})]),
    },
    "wallpaperengine": {
        "tint": (120, 108, 224), "profile": ("Ambiance", "Mood"),
        "keys": [key("wallpaperengine", a, "wallpaper" + (f"-{f}" if f else "")) for a, f in
                 [("wallpaper", ""), ("playlist", "playlist"), ("next", "next"), ("pause", "pause"), ("stopplay", "stop"),
                  ("mute", "mute"), ("unmute", "unmute"), ("profile", "profile"), ("play", "play")]],
        "deck": ("Fonds, playlists, pause et son : tout Wallpaper Engine sous la main", "Wallpapers, playlists, pause and sound: all of Wallpaper Engine at hand"),
        "settings": [("wallpaper", {"file": r"C:\Fonds\aurore\project.json", "target": "monitor", "monitor": 0}, None, ("Un fond précis, sur l'écran de votre choix", "A specific wallpaper, on the screen you choose")),
                     ("playlist", {"playlist": ("Soirée", "Evening")}, None, ("Lancez une playlist enregistrée", "Start a saved playlist"))],
        "film": (("L'icône bouge à l'appui, puis montre ce que fera le prochain", "The icon moves on press, then shows what the next one will do"),
                 [("wallpaper-pause", ("Au repos", "Idle")), ("wallpaper-pause@7", ("À l'appui", "On press")), ("wallpaper-play", ("Prêt à reprendre", "Ready to resume"))]),
        "steps": (("Avant de jouer : fond arrêté et overlay affiché", "Before playing: wallpaper stopped and overlay shown"),
                  [do("wallpaperengine", "stop", {}), wait(300), do("rtssosd", "osd", {"mode": "on"})]),
    },
    "pcactivity": {
        "tint": (52, 190, 120), "profile": ("Bureau", "Desk"),
        "keys": [key("pcactivity", "refresh", "activity")],
        "deck": ("La touche dit ce que fait le PC", "The key says what the PC is doing"),
        "settings": [],
        "film": (("Une onde passe à chaque changement d'activité", "A pulse runs at every change of activity"),
                 [("activity", ("Clavier ou souris utilisés", "Keyboard or mouse in use")), ("activity-game", ("Jeu en plein écran", "Fullscreen game")), ("activity-away", ("Personne depuis 2 minutes", "Nobody for 2 minutes"))]),
    },
    "weather": {
        "tint": (92, 160, 232), "profile": ("Bureau", "Desk"),
        "keys": [key("weather", "current", "weather-sun", CITY), key("weather", "forecast", "weather-forecast", {**CITY, "forecastDay": "tomorrow"}),
                 key("weather", "current", "weather-partly", {**CITY, "city": "Lyon"}), key("weather", "current", "weather-snow", {**CITY, "city": "Grenoble"}),
                 key("weather", "current", "weather-storm", {**CITY, "city": "Toulouse"})],
        "deck": ("La météo de vos villes et la prévision de demain (exemples)", "The weather in your cities and tomorrow's forecast (samples)"),
        "settings": [("current", CITY, None, ("Votre ville suffit : ni compte, ni clé", "Your city is enough: no account, no key")),
                     ("forecast", {**CITY, "forecastDay": "tomorrow"}, None, ("Prévision pour aujourd'hui ou demain", "Forecast for today or tomorrow"))],
        "film": (("Des ciels vivants : pluie, neige, brouillard, éclairs, étoiles", "Living skies: rain, snow, fog, lightning, stars"),
                 [("weather-rain@6", ("Pluie", "Rain")), ("weather-snow@20", ("Neige", "Snow")), ("weather-fog@10", ("Brouillard", "Fog")), ("weather-storm@3", ("Orage", "Storm")), ("weather-night@12", ("Nuit claire", "Clear night"))], "sans ordre"),
    },
    "youtube": {
        "tint": (226, 62, 66), "profile": ("Direct", "Live"),
        "keys": [key("youtube", "viewers", "viewers"), key("youtube", "chat", "chat", {"message": HELLO}),
                 key("youtube", "chat", "chat-links", {"message": ("Le Discord est en description", "Discord link is below")}),
                 key("youtube", "videos", "videos", {"channel": "@NovyDeck"})],
        "deck": ("Vos spectateurs, vos messages, les nouvelles vidéos (exemples)", "Your viewers, your messages, new videos (samples)"),
        "settings": [("chat", {"message": HELLO}, lambda lang: [{"type": "status", "connected": True}], ("Un message par touche, dans votre direct ou un autre", "One message per key, in your live stream or another one")),
                     ("videos", {"channel": "@NovyDeck"}, lambda lang: [{"type": "channel", "name": "NovyDeck"}], ("Les nouvelles vidéos d'une chaîne, sans compte", "New videos of a channel, no account needed"))],
        "film": (("La bulle s'anime pendant l'envoi, puis une coche confirme", "The bubble moves while sending, then a check mark confirms"),
                 [("chat", ("Au repos", "Idle")), ("chat-send@10", ("Envoi", "Sending")), ("chat-send@34", ("Envoyé", "Sent"))]),
        "steps": (("Un mot dans le chat, puis l'écran masqué", "A word in the chat, then a covered screen"),
                  [do("youtube", "chat", {"message": ("Je reviens dans 5 minutes", "Back in 5 minutes")}), wait(500), do("oledsaver", "saver", {"mode": "on"})]),
    },
    "emeet": {
        "tint": (0, 176, 206), "profile": ("Caméra", "Camera"),
        "keys": [key("emeet", "lens", "camera-lens"), key("emeet", "adjust", "camera-brighter", {"control": "brightness", "change": "up"}),
                 key("emeet", "adjust", "camera-darker", {"control": "brightness", "change": "down"}), key("emeet", "light", "camera-light", {"color": "#00ddff"}),
                 key("emeet", "cut", "camera-cut"), key("emeet", "adjust", "camera-saturation", {"control": "saturation", "change": "up"}),
                 key("emeet", "adjust", "camera-warmth", {"control": "white", "change": "up"}), key("emeet", "adjust", "camera-focus", {"control": "focus", "change": "auto"}),
                 key("emeet", "reset", "camera-reset")],
        "deck": ("Objectif, image, voyant : votre caméra sur vos touches", "Lens, image, light: your camera on your keys"),
        "settings": [("adjust", {"control": "white", "change": "up", "step": 5}, lambda lang: [CAMERA], ("Dix réglages : augmenter, diminuer, fixer ou automatique", "Ten settings: raise, lower, set or automatic")),
                     ("light", {"mode": "cycle", "colors": ["#00ddff", "#ff2896", "#ff6a00"]}, lambda lang: [CAMERA], ("Vos couleurs de voyant, à tour de rôle", "Your light colours, in turn"))],
        "film": (("L'anneau passe d'un objectif à l'autre", "The ring moves from one lens to the other"),
                 [("camera-lens", ("Grand angle", "Wide")), ("camera-lens@5", ("Changement", "Switching")), ("camera-tele", ("Téléobjectif", "Telephoto"))]),
        "steps": (("Une ambiance en un appui : objectif, chaleur, voyant", "A mood in one press: lens, warmth, light"),
                  [do("emeet", "lens", {"lens": "tele"}), do("emeet", "adjust", {"control": "white", "change": "set", "value": 30}), do("emeet", "light", {"mode": "set", "color": "#ff6a00"})]),
    },
    "nvidia": {
        "tint": (92, 158, 22), "profile": ("Jeu", "Game"),
        "keys": [key("nvidia", "effect", "nvidia-noise", {"effect": "noise_removal"}), key("nvidia", "effect", "nvidia-blur", {"effect": "background_blur"}),
                 key("nvidia", "effect", "nvidia-eyes", {"effect": "eye_contact"}), key("nvidia", "level", "nvidia-more-blur", {"effect": "background_blur", "change": "up"}),
                 key("nvidia", "replay", "nvidia-replay"), key("nvidia", "record", "nvidia-record"), key("nvidia", "screenshot", "nvidia-screenshot"),
                 key("nvidia", "overlay", "nvidia-overlay"), key("nvidia", "stats", "nvidia-stats"), key("nvidia", "tool", "nvidia-instant")],
        "deck": ("Broadcast, relecture, capture, statistiques : NVIDIA sur vos touches", "Broadcast, replay, capture, statistics: NVIDIA on your keys"),
        "settings": [("effect", {"effect": "background_blur", "mode": "toggle"}, lambda lang: [BROADCAST], ("Quatorze effets de Broadcast au choix", "Fourteen Broadcast effects to choose from")),
                     ("replay", {}, lambda lang: [OVERLAY], ("Le raccourci suit celui de NVIDIA App", "The shortcut follows the one in the NVIDIA app"))],
        "film": (("La touche s'allume avec l'effet", "The key lights up with the effect"),
                 [("nvidia-switch", ("Éteint", "Off")), ("nvidia-switch@6", ("Appui", "Press")), ("nvidia-switch@30", ("Allumé", "On"))]),
        "steps": (("Prêt pour un appel en un appui : bruit, flou, regard", "Ready for a call in one press: noise, blur, eyes"),
                  [do("nvidia", "effect", {"effect": "noise_removal", "mode": "on"}), do("nvidia", "effect", {"effect": "background_blur", "mode": "on"}), do("nvidia", "effect", {"effect": "eye_contact", "mode": "on"})]),
    },
    "eurotruck": {
        "tint": (214, 124, 28), "profile": ("Camion", "Truck"),
        "keys": [key("eurotruck", "lights", "truck-lights"), key("eurotruck", "signal", "truck-left"), key("eurotruck", "signal", "truck-hazard", {"command": "flasher4way"}), key("eurotruck", "signal", "truck-right", {"command": "rblinker"}),
                 key("eurotruck", "engine", "truck-engine"), key("eurotruck", "brake", "truck-park"), key("eurotruck", "horn", "truck-horn"),
                 key("eurotruck", "cruise", "truck-cruise"), key("eurotruck", "truck", "truck-trailer", {"command": "attach"}), key("eurotruck", "trip", "truck-map")],
        "deck": ("Phares, klaxon, freins, régulateur : le camion sur vos touches", "Lights, horn, brakes, cruise control: the truck on your keys"),
        "settings": [("lights", {"command": "light"}, lambda lang: [truck(["L"])], ("La touche suit celle de votre profil de jeu", "The key follows your game profile")),
                     ("cruise", {"command": "cruiectrlinc"}, lambda lang: [truck([])], ("Une commande sans touche ? Choisissez-la ici", "A control without a key? Pick one here"))],
        "film": (("Le klaxon sonne tant que vous tenez la touche", "The horn sounds as long as you hold the key"),
                 [("truck-horn", ("Repos", "Idle")), ("truck-horn@4", ("Appui", "Press")), ("truck-horn@12", ("Envoyé", "Sent"))]),
        "steps": (("Prêt à partir en un appui : moteur, phares, frein à main", "Ready to go in one press: engine, lights, parking brake"),
                  [do("eurotruck", "engine", {"command": "engine"}), do("eurotruck", "lights", {"command": "light"}), do("eurotruck", "brake", {"command": "parkingbrake"})]),
    },
    "discord": {
        "tint": (98, 110, 236), "profile": ("Discord", "Discord"),
        "keys": [key("discord", "mute", "discord-mute"), key("discord", "deafen", "discord-hear"),
                 key("discord", "channel", "discord-voice", {"channel": "2", "name": ("Salon vocal", "Voice room")}),
                 key("discord", "channel", "discord-text", {"channel": "1", "name": ("général", "general"), "text": True}),
                 key("discord", "volume", "discord-louder", {"change": "up"}), key("discord", "volume", "discord-quieter", {"change": "down"}),
                 key("discord", "volume", "discord-mic", {"side": "input", "change": "set", "value": 80}), key("discord", "leave", "discord-leave")],
        "deck": ("Micro, casque, salons, volume : Discord sur vos touches", "Mic, headset, channels, volume: Discord on your keys"),
        "settings": [("channel", {"guild": "10", "channel": "2", "name": ("Salon vocal", "Voice room")}, servers, ("Vos salons se choisissent dans une liste", "Pick your channels from a list")),
                     ("mute", {"mode": "talk"}, lambda lang: [DISCORD], ("Couper, rouvrir, ou parler en maintenant", "Mute, unmute, or talk while held"))],
        "film": (("Le micro coupé se voit de loin", "A muted mic shows from afar"),
                 [("discord-mute", ("Ouvert", "Open")), ("discord-mute@3", ("Appui", "Press")), ("discord-muted", ("Coupé", "Muted"))]),
        "steps": (("Une pause en un appui : micro coupé, écran masqué", "A break in one press: mic muted, screen covered"),
                  [do("discord", "mute", {"mode": "on"}), do("oledsaver", "saver", {"mode": "on"})]),
    },
}
