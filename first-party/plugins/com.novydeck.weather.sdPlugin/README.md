# NovyDeck Weather / Météo

Native Windows Stream Deck plugin showing current weather and daily forecasts (today or tomorrow) using Open-Meteo — no API key required. Configure a city name (geocoded automatically) or latitude/longitude coordinates, °C/°F unit, optional city label, and refresh interval (default 15 min, minimum 5 min). Press any key to force an immediate refresh. No network request is issued when no weather key is visible. Offline or error states render a neutral grey icon with `--` and log a single line without spam.

Plugin Windows natif affichant la météo actuelle et les prévisions (aujourd'hui ou demain) via Open-Meteo, sans clé API. Configurez une ville (géocodage automatique) ou des coordonnées latitude/longitude, l'unité °C/°F, le nom de ville optionnel et l'intervalle de rafraîchissement (15 min par défaut, 5 min minimum). Appuyez sur une touche pour forcer un rafraîchissement immédiat. Aucune requête réseau n'est effectuée lorsqu'aucune touche n'est visible. Hors ligne ou en erreur : icône grise et `--`, journal sur une ligne.

## Attribution

Weather data by Open-Meteo.com (CC BY 4.0) — https://open-meteo.com/

See `NOTICE` for third-party data, icon geometry, and font attributions.

Install the `.streamDeckPlugin` archive produced by the Windows CI. Source: `first-party/weather` and `first-party/novydeck-sdk`.
