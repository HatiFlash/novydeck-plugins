# OLED Saver (source / code source)

EN: Version 1.1.1 resolves saved screen selections by exact name and rectangle, name alone, rectangle alone, then index. A remembered rectangle is an identification hint, not the overlay bounds: the overlay covers the current screen bounds. A saved name with changed geometry logs a diagnostic. The inspector's screen list and its existing settings format are unchanged in this source-only update; selecting a screen again saves its current geometry. Older `monitor` settings remain valid.

FR : La version 1.1.1 retrouve un écran par nom et rectangle exacts, par nom seul, par rectangle seul, puis par index. Le rectangle mémorisé sert à retrouver l'écran ; le masque couvre toujours ses coordonnées actuelles. Un nom enregistré avec une géométrie modifiée produit un message de journal. La liste de l'inspecteur et le format des réglages ne changent pas ici ; resélectionner un écran enregistre ses coordonnées actuelles. Les anciens réglages `monitor` restent valables.

The packaged manifest and inspector are under `first-party/plugins/com.novydeck.oledsaver.sdPlugin/`, outside this source-only change's authorized file scope. / Le manifeste et l'inspecteur distribués se trouvent hors du périmètre autorisé de cette modification du code source.
