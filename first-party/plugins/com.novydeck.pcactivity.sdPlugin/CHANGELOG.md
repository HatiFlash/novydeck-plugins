# Changelog

## 0.2.0
- The key now says what the PC is doing (gaming, video, active, away), with a heartbeat when it changes / La touche dit ce que fait le PC (en jeu, vidéo, actif, au repos), avec une onde à chaque changement.
- Action names in French / Noms des actions en français.

## 0.1.1
- New key icons: one clear white pictogram on the plugin color / Nouvelles icônes de touches : un pictogramme blanc net sur la couleur du plugin.

## 0.1.0
- Initial release: publishes `input.idle_seconds`, `gamepad.recent_seconds` (XInput `dwPacketNumber` across 4 ports, finite sentinel when absent/idle), and conservative `game.fullscreen` / `video.fullscreen_playing` (`false` when windowed, `unknown` when fullscreen identity is uncertain), gated by `novydeckCapabilities.pluginStates` / Version initiale : publie `input.idle_seconds`, `gamepad.recent_seconds` (XInput `dwPacketNumber` sur 4 ports, sentinelle finie si absente/inactive), ainsi que `game.fullscreen` / `video.fullscreen_playing` prudents (`false` hors plein écran, `unknown` si l'identité plein écran est incertaine), conditionnés par `novydeckCapabilities.pluginStates`.
