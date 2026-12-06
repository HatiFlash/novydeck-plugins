# NovyDeck PC Activity / Activité PC

EN: Local Windows activity sensor plugin for NovyDeck 0.21+. Publishes read-only plugin states over the local SDK WebSocket (when the host advertises `pluginStates: 1`):
- `input.idle_seconds` (number, s): keyboard/mouse idle time from `GetLastInputInfo` + `GetTickCount64` (`unknown` on OS error or invalid wrap).
- `gamepad.recent_seconds` (number, s): seconds since the last XInput `dwPacketNumber` change across ports 0..3. Reports a finite sentinel `>= 86400` s when no gamepad is connected or no packet has changed since startup (so `< N` evaluates to `false`, not `unknown`); reports `unknown` on XInput query error.
- `game.fullscreen` (bool): `false` when the foreground window is not fullscreen on its monitor; `unknown` when fullscreen identity is uncertain in 0.1.0.
- `video.fullscreen_playing` (bool): `false` when the foreground window is not fullscreen on its monitor; `unknown` when fullscreen media identity is uncertain in 0.1.0.

No data leaves the PC. No OLED or Home Assistant action is performed by this plugin. Requires Windows 10+ and NovyDeck 0.21.0+.

FR : Plugin capteur d'activité PC local sous Windows pour NovyDeck 0.21+. Publie des états en lecture seule sur le WebSocket SDK local (lorsque l'hôte annonce `pluginStates: 1`) :
- `input.idle_seconds` (nombre, s) : durée d'inactivité clavier/souris via `GetLastInputInfo` + `GetTickCount64` (`unknown` en cas d'erreur OS ou de dépassement invalide).
- `gamepad.recent_seconds` (nombre, s) : secondes écoulées depuis la dernière variation `dwPacketNumber` XInput sur les ports 0..3. Publie une sentinelle finie `>= 86400` s si aucune manette n'est connectée ou si aucun paquet n'a varié depuis le démarrage (la condition `< N` vaut donc `false` et non `unknown`) ; `unknown` en cas d'erreur d'interrogation XInput.
- `game.fullscreen` (bool) : `false` lorsque la fenêtre au premier plan n'est pas plein écran sur son moniteur ; `unknown` lorsque l'identité plein écran est incertaine en 0.1.0.
- `video.fullscreen_playing` (bool) : `false` lorsque la fenêtre au premier plan n'est pas plein écran sur son moniteur ; `unknown` lorsque la lecture vidéo plein écran est incertaine en 0.1.0.

Aucune donnée ne quitte le PC. Aucune action OLED ou Home Assistant n'est effectuée par ce plugin. Nécessite Windows 10+ et NovyDeck 0.21.0+.
