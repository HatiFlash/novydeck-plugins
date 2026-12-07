# NovyDeck PC Activity / Activité PC

EN: Local Windows activity sensor plugin for NovyDeck 0.21+. Publishes read-only plugin states over the local SDK WebSocket (when the host advertises `pluginStates: 1`):
- `input.idle_seconds` (number, s): keyboard/mouse idle time from `GetLastInputInfo` + `GetTickCount64` (`unknown` on OS error or invalid wrap).
- `gamepad.recent_seconds` (number, s): seconds since the last XInput `dwPacketNumber` change across ports 0..3. Reports a finite sentinel `>= 86400` s when no gamepad is connected or no packet has changed since startup (so `< N` evaluates to `false`, not `unknown`); reports `unknown` on XInput query error.
- `game.fullscreen` (bool): per-monitor fullscreen (including borderless). `true` only for an executable configured in `games` or a Windows D3D fullscreen notification; known browser/player/shell/Notepad exclusions return `false`. Other fullscreen windows return `unknown`, not `false` or `true`: geometry cannot prove whether a borderless app is a game. Configure each borderless game in `games` for reliable detection; an unconfigured game may therefore not activate a condition requiring `true`. Non-fullscreen windows return `false`.
- `video.fullscreen_playing` (bool): fullscreen plus a matching Windows GSMTC media session in Playing state; paused/stopped returns `false`; missing/mismatched media session returns `unknown`. GSMTC is read at most every 2 seconds per foreground executable.

Global settings (`didReceiveGlobalSettings`) accept `nonGames` (excluded executable basenames) and `games` (explicitly included executable basenames) arrays; both are case-insensitive, `games` takes precedence. An absent key retains the built-in defaults. Example: `{"nonGames":["chrome.exe","vlc.exe","discord.exe"],"games":["mygame.exe"]}`. An empty `nonGames` array disables built-in exclusions. Configuration is local; no process paths or window titles are logged.

No data leaves the PC. No OLED or Home Assistant action is performed by this plugin. Requires Windows 10+ and NovyDeck 0.21.0+.

FR : Plugin capteur d'activité PC local sous Windows pour NovyDeck 0.21+. Publie des états en lecture seule sur le WebSocket SDK local (lorsque l'hôte annonce `pluginStates: 1`) :
- `input.idle_seconds` (nombre, s) : durée d'inactivité clavier/souris via `GetLastInputInfo` + `GetTickCount64` (`unknown` en cas d'erreur OS ou de dépassement invalide).
- `gamepad.recent_seconds` (nombre, s) : secondes écoulées depuis la dernière variation `dwPacketNumber` XInput sur les ports 0..3. Publie une sentinelle finie `>= 86400` s si aucune manette n'est connectée ou si aucun paquet n'a varié depuis le démarrage (la condition `< N` vaut donc `false` et non `unknown`) ; `unknown` en cas d'erreur d'interrogation XInput.
- `game.fullscreen` (bool) : plein écran sur le moniteur de l'avant-plan, y compris sans bordure ; `true` uniquement pour un exécutable inscrit dans `games` ou une notification Windows D3D plein écran ; navigateurs, lecteurs, shell et Notepad connus → `false`. Une autre fenêtre plein écran → `unknown` (ni `false` ni `true`) : sa géométrie ne prouve pas qu'il s'agit d'un jeu. Inscrire chaque jeu sans bordure dans `games` pour le détecter de manière fiable ; un jeu non déclaré peut donc ne pas activer une condition qui exige `true`. Hors plein écran → `false`.
- `video.fullscreen_playing` (bool) : plein écran et session média Windows GSMTC du processus en lecture → `true`, en pause/arrêt → `false`, session absente/non attribuable → `unknown`.

Réglages globaux (`didReceiveGlobalSettings`) : listes de noms d'exécutables `nonGames` (exclusions) et `games` (inclusions prioritaires), insensibles à la casse. Les listes absentes conservent les valeurs par défaut ; `nonGames: []` désactive les exclusions par défaut. Aucun chemin ni titre de fenêtre journalisé.

Aucune donnée ne quitte le PC. Aucune action OLED ou Home Assistant n'est effectuée par ce plugin. Nécessite Windows 10+ et NovyDeck 0.21.0+.
