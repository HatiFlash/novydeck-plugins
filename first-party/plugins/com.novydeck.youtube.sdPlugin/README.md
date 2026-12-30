# NovyDeck YouTube Live

EN: See how many people watch your YouTube live stream, send ready-made messages to its chat, and follow the new videos of a channel, from your deck.

FR : Voyez combien de personnes regardent votre direct YouTube, envoyez des messages tout prêts dans son chat et suivez les nouvelles vidéos d'une chaîne, depuis votre deck.

## Keys / Touches

- **Live Viewers / Spectateurs du direct**: the current count, refreshed every 15 seconds, with the last ten minutes as a curve. A press opens the live stream; without one, it checks again at once. / Le nombre actuel, relu toutes les 15 secondes, et la courbe des dix dernières minutes. Un appui ouvre le direct ; s'il n'y en a pas, il vérifie tout de suite.
- **Send to Chat / Envoyer dans le chat**: sends your message (200 characters at most) under your name. Nothing is ever sent without a press. / Envoie votre message (200 caractères au plus) sous votre nom. Rien n'est jamais envoyé sans appui.
- **New Videos / Nouvelles vidéos**: how many videos a channel has put online since your last press, checked every 5 minutes. A press opens the channel, or its latest video, and starts again from zero. No account needed. / Combien de vidéos une chaîne a mises en ligne depuis votre dernier appui, vérifié toutes les 5 minutes. Un appui ouvre la chaîne, ou sa dernière vidéo, et repart de zéro. Sans compte.

The first two use your own current live stream, or any other one if you paste its link. / Les deux premières suivent votre direct en cours, ou un autre si vous collez son lien.

## Setup / Mise en place

Only for the live stream keys. / Seulement pour les touches du direct.

YouTube asks every app for its own Google credentials. They are free, and you create them once. / YouTube demande à chaque application ses propres identifiants Google. Ils sont gratuits et se créent une seule fois.

1. Create a project in [Google Cloud](https://console.cloud.google.com/projectcreate). / Créez un projet dans Google Cloud.
2. Enable [YouTube Data API v3](https://console.cloud.google.com/apis/library/youtube.googleapis.com). / Activez « YouTube Data API v3 ».
3. Set up the consent screen as **External**, then publish it **In production** ([Audience](https://console.cloud.google.com/auth/audience)). In Testing mode, Google drops the connection after 7 days. / Réglez l'écran de consentement sur **Externe**, puis publiez-le **En production**. En mode Test, Google coupe la connexion au bout de 7 jours.
4. Create a **Desktop app** client ([Clients](https://console.cloud.google.com/auth/clients)) and download its JSON file. / Créez un client **Application de bureau** et téléchargez son fichier JSON.
5. In the key settings, choose this file, then sign in. Google warns that the app is not verified: it is your own, so open **Advanced** to continue. / Dans les réglages de la touche, choisissez ce fichier, puis connectez-vous. Google prévient que l'application n'est pas validée : c'est la vôtre, ouvrez **Paramètres avancés** pour continuer.

## Privacy / Vie privée

Your sign-in is encrypted by Windows (DPAPI) for your session in `%APPDATA%\NovyDeck\plugins\com.novydeck.youtube\secrets.bin`. It goes only to Google, and is never part of an exported profile. No telemetry. **Disconnect** deletes the file; you can also withdraw access in your [Google account](https://myaccount.google.com/connections).

Votre connexion est chiffrée par Windows (DPAPI) pour votre session, dans ce fichier. Elle ne va qu'à Google et ne fait jamais partie d'un profil exporté. Aucune télémétrie. **Déconnecter** supprime le fichier ; vous pouvez aussi retirer l'accès depuis votre compte Google.

The only YouTube permission that allows writing in a chat (`youtube.force-ssl`) is broad: Google describes it as managing your account. The plugin only reads live streams and sends your messages. / La seule autorisation YouTube qui permet d'écrire dans un chat est large : Google la décrit comme la gestion de votre compte. Le plugin ne fait que lire les directs et envoyer vos messages.

## Limits / Limites

- New Videos counts up to 15, the most YouTube gives, Shorts and live streams included. / Nouvelles vidéos compte jusqu'à 15, le maximum donné par YouTube, Shorts et directs compris.
- Google gives each project 10,000 free units a day. A reading costs 1, a message 20: a live stream followed all day (5,760) still leaves room for about 200 messages. / Google offre 10 000 unités par jour et par projet. Une lecture en coûte 1, un message 20 : un direct suivi toute la journée (5 760) laisse encore environ 200 messages.
- `—` instead of a number: YouTube gives no count, because nobody is watching yet or because the count is hidden on the video. / « — » à la place du nombre : YouTube n'en donne pas, car personne ne regarde encore ou le compteur est masqué sur la vidéo.
- Not yet tried on a real live stream: checked against a simulated YouTube server. / Pas encore essayé sur un vrai direct : vérifié avec un serveur YouTube simulé.
