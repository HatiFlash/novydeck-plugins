# Changelog

## 1.3.1
- The map of your screens matches Windows when a screen is scaled (125 %, 150 %…): true size, position and resolution / Le plan des écrans correspond à Windows quand un écran est agrandi (125 %, 150 %…) : vraie taille, vraie position, vraie résolution.
- The starry night and the clock are sharp on scaled screens / La nuit étoilée et l'heure sont nettes sur les écrans agrandis.

## 1.3.0
- New settings window: the key at the top, choices side by side, lists with a search, less text, undo and back to defaults. Follows the NovyDeck theme from 0.26 / Nouvelle fenêtre de réglages : la touche en haut, les choix côte à côte, des listes avec recherche, moins de texte, annuler et tout remettre par défaut. Suit le thème de NovyDeck à partir de la 0.26.
- A map of your screens: click the ones to cover / Un plan de vos écrans : cliquez sur ceux à masquer.

## 1.2.0
- New key animation: the screen collapses like an old TV, the moon rises and the stars twinkle for as long as a screen is covered / Nouvelle animation de touche : l'écran s'éteint comme un vieux téléviseur, la lune se lève et les étoiles scintillent tant qu'un écran est couvert.
- The real screen also switches off like an old TV, and opens again smoothly / Le vrai écran s'éteint lui aussi comme un vieux téléviseur, et se rouvre en douceur.
- New "On screen" setting: pure black (default), starry night, or a dim clock that moves every minute. Nothing stays lit in the same place / Nouveau réglage « À l'écran » : noir pur (par défaut), nuit étoilée, ou heure discrète qui change de place chaque minute. Rien ne reste allumé au même endroit.
- "Close on mouse movement" ignores a mouse that has not really moved / « Fermer au mouvement de la souris » ignore une souris qui n'a pas vraiment bougé.
- Action names in French / Noms des actions en français.

## 1.1.4
- New key icons: one clear white pictogram on the plugin color / Nouvelles icônes de touches : un pictogramme blanc net sur la couleur du plugin.
- The key now shows the moon pictogram with an ON/OFF badge instead of plain text / La touche affiche la lune avec un badge ON/OFF au lieu d'un simple texte.

## 1.1.3
- New "Main screen only" option in "Screens to cover": only the Windows primary screen is covered, resolved at press time (follows a change of main screen or numbering). OFF closes it even if another key opened it or the order changed. Existing settings are unchanged / Nouvelle option « Écran principal uniquement » dans « Écrans à masquer » : seul l'écran principal Windows est masqué, déterminé au moment de l'appui (suit un changement d'écran principal ou de numérotation). OFF le ferme même s'il a été ouvert par une autre touche ou si l'ordre a changé. Les réglages existants sont inchangés.
- Saved screens are now resolved position first (exact name+rectangle, exact rectangle, name, then index); this supersedes the 1.1.1 rule "name prevails over a stale rectangle": from 1.1.3 an exact position prevails, so a Windows renumbering no longer covers the wrong screen. OFF and the inspector (preselected screens) use the same resolution / Les écrans enregistrés sont résolus par la position d'abord (nom et rectangle exacts, rectangle exact, nom, puis index) ; cela remplace la règle 1.1.1 « le nom prévaut sur un rectangle périmé » : à partir de 1.1.3, la position exacte prévaut, donc une renumérotation Windows ne masque plus le mauvais écran. OFF et l'inspecteur (écrans présélectionnés) utilisent la même résolution.

## 1.1.2
- Action ACK: when the host offers it (NovyDeck 0.21+), the plugin acknowledges automatic requests only after the screen effect is verified; duplicate requests are rejected. Older hosts do not offer it and behave as before / ACK d'action : si l'hôte le propose (NovyDeck 0.21+), le plugin n'acquitte les requêtes automatiques qu'après vérification de l'effet à l'écran ; les doublons sont refusés. Les hôtes plus anciens ne le proposent pas et fonctionnent comme avant.

## 1.1.1
- A saved monitor name now takes precedence over a stale saved rectangle. Overlays use the selected monitor's current bounds; a stale rectangle produces a diagnostic. When no name matches, the saved rectangle and then the index remain fallback choices. The inspector applies the same priority (one preselected screen per saved entry) and leaves existing settings untouched until modified / Le nom d'écran enregistré prévaut désormais sur un ancien rectangle. Le masque utilise les coordonnées actuelles de l'écran retenu ; un rectangle périmé est signalé dans le journal. Si le nom est introuvable, le rectangle puis l'index restent des recours. L'inspecteur applique la même priorité (un seul écran présélectionné par entrée enregistrée) et conserve les réglages existants tant qu'ils ne sont pas modifiés.
- Existing single-monitor settings remain supported / Les anciens réglages à écran unique restent compatibles.

## 1.1.0
- Choose which screens to black out: tick screens in the inspector, or pick "All except the main screen" (recommended for cinema mode: the Windows primary screen stays visible, whatever the numbering). Ticked screens are remembered by name, position and size, so OFF still finds them if numbering changes / Choix des écrans à masquer : cases à cocher, ou « Tous sauf l'écran principal » (recommandé en mode cinéma : l'écran principal Windows reste visible, quelle que soit la numérotation). Les écrans cochés sont mémorisés par nom, position et taille.
- Cinema mode: monitor "All screens"; OFF also closes overlays opened with the same index even if the screen name/order changed, OFF "all" closes every overlay / Mode cinéma : « Tous les écrans » ; OFF ferme aussi les fenêtres ouvertes avec le même index même si le nom ou l'ordre des écrans a changé.
- New "Keep focus" option: no focus stolen, keyboard does not close, click still does / Nouvelle option « Garder le focus » : pas de vol de focus, le clavier ne ferme pas, le clic ferme.
- Existing settings behave as before / Réglages existants inchangés.

## 1.0.4
- Overlays are tracked by screen name, so another key can close them / Fenêtres suivies par nom d'écran : une autre touche peut les fermer.
- Explicit ON / OFF modes besides Toggle / Modes ON et OFF explicites en plus de Basculer.

## 1.0.2
- Distinct sleeping display logo and matching action icon / Logo écran en veille distinct et icône d’action assortie.
- Redesigned bilingual settings inspector / Inspecteur repensé FR/EN.

## 1.0.1
- Key text is drawn over the background without a black box around letters / Texte des touches sans cadre noir autour des lettres.

## 1.0.0
- Initial per-monitor black fullscreen window and offline property inspector.
