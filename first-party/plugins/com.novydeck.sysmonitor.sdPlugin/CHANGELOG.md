# Changelog

## 1.1.2
- Live readings: twice a second instead of every two seconds, and the key settles on the exact value three times faster / Mesures en direct : deux lectures par seconde au lieu d'une toutes les deux secondes, et la touche arrive trois fois plus vite sur la valeur exacte.
- GPU load no longer shows "unavailable" on PCs with many programs open: Windows then lists hundreds of GPU engines, more than the plugin accepted / La charge du GPU n'affiche plus « indisponible » quand beaucoup de programmes sont ouverts : Windows liste alors des centaines de moteurs GPU, plus que le plugin n'en acceptait.

## 1.1.0
- Round gauges that glide between readings, with the recent curve behind them / Jauges rondes qui glissent d'une mesure à l'autre, avec la courbe récente en fond.
- GPU load now counts programs started after the plugin / La charge du GPU compte aussi les programmes lancés après le plugin.
- Only the sensors of visible keys are read, and the NVIDIA library is loaded once / Seuls les capteurs des touches visibles sont lus, et la bibliothèque NVIDIA n'est chargée qu'une fois.
- Action names in French / Noms des actions en français.

## 1.0.4
- New key icons: one clear white pictogram on the plugin color / Nouvelles icônes de touches : un pictogramme blanc net sur la couleur du plugin.

## 1.0.2
- CPU thermal-zone reading via Windows PDH when available (Kelvin converted and range checked); GPU remains NVIDIA NVML only. Missing sensors show N/D and a localized unavailable label / Température des zones thermiques via PDH si disponible ; GPU via NVIDIA NVML uniquement, capteurs absents signalés sans valeur inventée.
- Distinct CPU gauge logo and matching action icons / Logo jauge CPU distinct et icônes d’action assorties.

## 1.0.1
- Key text is drawn over the background without a black box around letters / Texte des touches sans cadre noir autour des lettres.

## 1.0.0
- Initial native CPU, RAM, PDH GPU and optional NVIDIA NVML monitor.
