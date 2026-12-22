# Changelog

## 0.1.1
- New key icons: one clear white pictogram on the plugin color / Nouvelles icônes de touches : un pictogramme blanc net sur la couleur du plugin.

## 0.1.0
- Initial release: publishes `input.idle_seconds`, `gamepad.recent_seconds` (XInput `dwPacketNumber` across 4 ports, finite sentinel when absent/idle), and conservative `game.fullscreen` / `video.fullscreen_playing` (`false` when windowed, `unknown` when fullscreen identity is uncertain), gated by `novydeckCapabilities.pluginStates` / Version initiale : publie `input.idle_seconds`, `gamepad.recent_seconds` (XInput `dwPacketNumber` sur 4 ports, sentinelle finie si absente/inactive), ainsi que `game.fullscreen` / `video.fullscreen_playing` prudents (`false` hors plein écran, `unknown` si l'identité plein écran est incertaine), conditionnés par `novydeckCapabilities.pluginStates`.
