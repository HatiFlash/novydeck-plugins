# NovyDeck Discord

EN: Discord from your deck: microphone, headset, channels and volume. The keys follow Discord live.

FR : Discord depuis votre deck : micro, casque, salons et volume. Les touches suivent Discord en direct.

## Keys / Touches

- **Microphone / Micro**: mute, unmute, or talk while the key is held. / Coupe, rouvre, ou ouvre le micro tant que la touche est tenue.
- **Headset / Casque**: deafen or hear again. / Coupe ou rouvre le son et le micro.
- **Channel / Salon**: joins a voice channel (press again to leave) or shows a text one, picked from your servers. / Rejoint un salon vocal (second appui : le quitte) ou affiche un salon texte, choisi parmi vos serveurs.
- **Hang Up / Raccrocher**: leaves the voice channel. / Quitte le salon vocal.
- **Volume**: raises, lowers or sets the volume of Discord or of your microphone. / Monte, baisse ou fixe le volume de Discord ou de votre micro.

## Two ways to use it / Deux façons de l'utiliser

**Without connecting / Sans connexion** — Microphone and Headset only, as toggles. In Discord, Settings › Keybinds › Add a Keybind, choose "Toggle Mute" or "Toggle Deafen", click the box to record, then press the key on your deck. It sends Ctrl+Shift+F13 or Ctrl+Shift+F14. The key cannot show whether you are muted. / Micro et Casque seulement, en bascule. Dans Discord, Paramètres › Raccourcis clavier › Ajouter un raccourci, choisissez l'action, cliquez sur la case d'enregistrement, puis appuyez sur la touche de votre deck. Elle envoie Ctrl+Maj+F13 ou Ctrl+Maj+F14. La touche ne peut pas montrer si vous êtes coupé.

**Connected / Connecté** — everything, with live state. Discord only lets an application control the voice of the person who created it, so each user creates their own, free: / tout, avec l'état en direct. Discord ne laisse une application commander la voix que de la personne qui l'a créée : chacun crée donc la sienne, gratuite :

1. Create an application on the [Discord portal](https://discord.com/developers/applications). / Créez une application sur le portail Discord.
2. In OAuth2, add the redirect `http://localhost` and save. / Dans OAuth2, ajoutez la redirection `http://localhost` et enregistrez.
3. Copy the Application ID and the Client Secret into the settings of a key, connect, and accept in Discord. / Copiez l'Application ID et le Client Secret dans les réglages d'une touche, connectez-vous et acceptez dans Discord.

## Good to know / À savoir

- The connected mode needs the official Discord desktop app. Other clients may only offer the shortcuts. / Le mode connecté demande l'application Discord officielle. D'autres logiciels peuvent n'offrir que les raccourcis.
- Discord accepts one voice controller at a time, and takes control back when NovyDeck closes: a muted microphone may then open again. / Discord accepte un seul contrôleur de voix à la fois, et reprend la main quand NovyDeck se ferme : un micro coupé peut alors se rouvrir.

## Privacy / Vie privée

The plugin talks to Discord on this PC, and to discord.com only to sign in. Your application's secret and access are encrypted by Windows on this PC and are never saved in your profiles. No message is read. / Le plugin parle à Discord sur ce PC, et à discord.com seulement pour la connexion. Le secret de votre application et son accès sont chiffrés par Windows sur ce PC et jamais enregistrés dans vos profils. Aucun message n'est lu.

Not affiliated with Discord. / Sans lien avec Discord.
