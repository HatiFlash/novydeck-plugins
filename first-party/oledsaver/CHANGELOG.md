# OLED Saver source changelog / Historique du code OLED Saver

## 1.1.3

- EN: New `primary` scope (`monitor:"primary"`): covers only the Windows primary screen, resolved at press time; OFF closes it even if another key opened it or numbering changed. Unknown/absent values behave as before.
- FR : Nouveau scope `primary` (`monitor:"primary"`) : masque uniquement l'écran principal Windows, déterminé à l'appui ; OFF le ferme même s'il a été ouvert par une autre touche ou si la numérotation a changé. Valeurs inconnues/absentes : comportement inchangé.

## 1.1.1

- EN: A saved monitor name now takes precedence over a stale saved rectangle. Overlays use the selected monitor's current bounds; a stale rectangle produces a diagnostic. When no name matches, the saved rectangle and then the index remain fallback choices. Existing single-monitor settings remain supported.
- FR : Le nom d'écran enregistré prévaut désormais sur un ancien rectangle. Le masque utilise les coordonnées actuelles de l'écran retenu ; un rectangle périmé est signalé dans le journal. Si le nom est introuvable, le rectangle puis l'index restent des recours. Les anciens réglages à écran unique restent compatibles.

Note: the packaged plugin manifest, inspector and published documentation live in `first-party/plugins/com.novydeck.oledsaver.sdPlugin/` and are outside this source-only change's authorized file scope. / Le manifeste, l'inspecteur et la documentation distribuée se trouvent hors du périmètre de cette modification du code source.
