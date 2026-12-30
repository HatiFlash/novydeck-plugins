// Bannières du carrousel : les vraies touches du plugin, en grand, sur leur propre lumière.
// Usage : node banners.js <faces agrandies> <dossier de sortie> <gros plans de make.py> [plugins] [jaquettes]
// Les faces viennent de `render-previews` compilé avec `--features large`.
const { chromium } = require('playwright');
const { existsSync, mkdirSync, readFileSync } = require('fs');
const path = require('path');

const [faces, out, closeups, only, covers] = process.argv.slice(2);
// La première touche est la vedette ; les suivantes l'entourent.
const BANNERS = {
  clock: ['timer', 'clock', 'stopwatch', 'timer-end', 'clock-date'],
  counter: ['counter', 'note', 'clipboard', 'counter@5'],
  sysmonitor: ['gpu', 'cpu', 'ram', 'temperature', 'gpu-hot'],
  nowplaying: ['nowplaying', 'next', 'previous', 'nowplaying-change'],
  oledsaver: ['saver-on', 'saver-to-night@7', 'saver-off', 'saver-to-night@13'],
  rtssosd: ['osd-on', 'osd-off', 'osd-on@8'],
  signalrgb: ['lights-on', 'lights-off', 'lights-on@5'],
  homeassistant: ['state-on', 'state-sensor', 'state-level', 'state-off'],
  googleassistant: ['assistant-send@11', 'assistant-heat', 'assistant-music', 'assistant'],
  googlehome: ['house-on', 'house-off', 'house-busy', 'house-on@8'],
  wallpaperengine: ['wallpaper', 'wallpaper-playlist', 'wallpaper-pause', 'wallpaper-next', 'wallpaper-mute'],
  pcactivity: ['activity', 'activity-game', 'activity-away'],
  'com.barraider.stopwatch': ['com.barraider.stopwatch-1', 'com.barraider.stopwatch-2', 'com.barraider.stopwatch-0'],
  youtube: ['viewers', 'chat-send@34', 'chat', 'viewers-off', 'chat-links'],
  emeet: ['camera-tele', 'camera-brighter', 'camera-light-pink', 'camera-black', 'camera-light'],
  nvidia: ['nvidia-noise', 'nvidia-more-blur', 'nvidia-replay', 'nvidia-eyes', 'nvidia-stats'],
  eurotruck: ['truck-horn', 'truck-lights', 'truck-left', 'truck-park', 'truck-engine'],
  discord: ['discord-muted', 'discord-louder', 'discord-voice', 'discord-hear', 'discord-leave'],
  weather: ['weather-sun', 'weather-storm', 'weather-night', 'weather-snow', 'weather-rain'],
};
// Centre, taille et recul de chaque touche ; la vedette d'abord.
const PLACES = [
  [1270, 318, 372, 0], [1650, 214, 262, 1], [930, 196, 206, 1.6], [1668, 512, 196, 1.3], [968, 500, 168, 2],
];
// Jaquette du jeu qu'un plugin commande, posée debout derrière ses touches : <dossier des jaquettes>/<plugin>.jpg.
const COVER = { at: [1130, 312, 356, 534], keys: [[1474, 330, 300, 0], [1716, 196, 212, 0.8], [884, 470, 190, 1], [1716, 482, 196, 1], [1290, 536, 146, 0.6]] };
const cover = (id) => { const file = covers && path.join(covers, `${id}.jpg`); return file && existsSync(file) ? `data:image/jpeg;base64,${readFileSync(file).toString('base64')}` : null; };
const picture = (name) => {
  const [base, frame] = name.split('@');
  if (base.startsWith('com.')) return `data:image/png;base64,${readFileSync(path.join(closeups, `${base}.png`)).toString('base64')}`;
  const file = frame ? path.join(faces, base, `${frame.padStart(3, '0')}.png`) : path.join(faces, `${base}.png`);
  return `data:image/png;base64,${readFileSync(file).toString('base64')}`;
};
const key = (places) => (name, i) => {
  const [x, y, size, back] = places[i];
  const deep = Math.round(size * 0.1);
  // L'épaisseur de la touche, tranche par tranche.
  const side = Array.from({ length: deep }, (_, d) => `${-d * 0.62}px ${d * 0.8}px 0 ${d > deep - 3 ? '#030406' : `rgb(${38 - d * 0.7},${43 - d * 0.7},${54 - d * 0.8})`}`).join(',');
  return `<div class="key" style="left:${x - size / 2}px;top:${y - size / 2}px;width:${size}px;height:${size}px;z-index:${10 - back * 2 | 0};filter:blur(${back * 0.9}px) brightness(${1 - back * 0.1})">
    <div class="cap" style="border-radius:${size * 0.2}px;padding:${size * 0.055}px;box-shadow:${side},${-size * 0.16}px ${size * 0.3}px ${size * 0.3}px rgba(0,0,0,.62)">
    <div class="screen" style="border-radius:${size * 0.155}px;background-image:url(${picture(name)})"></div></div></div>`;
};
const box = (art) => {
  const [x, y, w, h] = COVER.at;
  const side = Array.from({ length: 26 }, (_, d) => `${-d * 0.62}px ${d * 0.5}px 0 rgb(${30 - d * 0.5},${33 - d * 0.5},${41 - d * 0.6})`).join(',');
  return `<div class="key" style="left:${x - w / 2}px;top:${y - h / 2}px;width:${w}px;height:${h}px;z-index:7"><div class="cap" style="border-radius:14px;background:url(${art}) center/cover;box-shadow:${side},-60px 80px 90px rgba(0,0,0,.6)"></div></div>`;
};
const page = (names, art) => `<style>
*{margin:0;box-sizing:border-box}body{width:1920px;height:640px;overflow:hidden;background:#07090f}
.light{position:absolute;inset:-160px;background:url(${picture(names[0])}) center/cover;filter:blur(120px) saturate(1.7) brightness(1.25);opacity:.8}
.shade{position:absolute;inset:0;background:linear-gradient(90deg,#07090f 0%,rgba(7,9,15,.93) 24%,rgba(7,9,15,.5) 46%,rgba(7,9,15,.12) 66%,rgba(7,9,15,.3) 100%),radial-gradient(900px 420px at 1270px 300px,rgba(255,255,255,.13),transparent 70%),linear-gradient(0deg,rgba(7,9,15,.72),transparent 42%)}
.key{position:absolute;perspective:1500px}
.cap{width:100%;height:100%;transform:rotateX(16deg) rotateY(-20deg) rotateZ(3deg);background:linear-gradient(140deg,#767f91,#2b303c 32%,#12151c 72%)}
.screen{position:relative;width:100%;height:100%;background-size:cover;overflow:hidden;box-shadow:0 0 0 2px #05060a,inset 0 0 0 1px rgba(255,255,255,.1)}
</style><div class="light"></div><div class="shade"></div>${art ? box(art) : ''}${names.map(key(art ? COVER.keys : PLACES)).join('')}`;
(async () => {
  const browser = await chromium.launch();
  await Promise.all(Object.entries(BANNERS).filter(([id]) => !only || only.split(',').includes(id)).map(async ([id, names]) => {
    const tab = await browser.newPage({ viewport: { width: 1920, height: 640 } });
    await tab.setContent(page(names, cover(id)));
    const folder = path.join(out, id);
    if (!existsSync(folder)) mkdirSync(folder, { recursive: true });
    await tab.screenshot({ path: path.join(folder, 'banner.jpg'), type: 'jpeg', quality: 88 });
    await tab.close();
  }));
  await browser.close();
})();
