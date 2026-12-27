// Photographie les vraies pages de réglages des plugins, hors ligne, comme dans NovyDeck : fenêtre
// à la hauteur du contenu, thème Bleu nuit, touche en direct. Usage : node settings.js pages.json
const { chromium } = require('playwright');
const { readFileSync } = require('fs');
const { pathToFileURL } = require('url');
const path = require('path');

const pages = JSON.parse(readFileSync(process.argv[2], 'utf8'));
// Aucun service n'est contacté : la page reçoit les réponses d'exemple de la scène.
const theme = { dark: true, press: true, colors: { bg: '#111723', card: '#18202e', sunken: '#090e16', over: '#1e2737', line: '#222b3a', border: '#455266', ink: '#eff3f9', soft: '#c7d1df', muted: '#a9b4c5', accent: '#4f8cff', onAccent: '#ffffff', good: '#34d399', warn: '#f5b84b', bad: '#ff7b93' } };
// Hauteurs de la fenêtre : celles de NovyDeck, moins ce qui dépasserait de l'image du magasin.
const [LOW, HIGH] = [360, 700];
const socket = (messages) => {
  window.WebSocket = class extends EventTarget {
    static OPEN = 1;
    constructor() {
      super();
      this.readyState = 1;
      window.sock = this;
      setTimeout(() => {
        this.onopen?.();
        for (const payload of messages) {
          this.onmessage?.({ data: JSON.stringify({ event: 'sendToPropertyInspector', context: 'preview', payload }) });
        }
      }, 0);
    }
    send() {}
    close() { this.readyState = 3; }
  };
};
(async () => {
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 520, height: 560 }, deviceScaleFactor: 1 });
  await Promise.all(pages.map(async (scene) => {
    const page = await context.newPage();
    page.on('pageerror', (error) => console.error(scene.out, String(error)));
    await page.addInitScript(socket, scene.messages || []);
    await page.goto(pathToFileURL(path.join(scene.folder, scene.page || 'inspector.html')).href);
    await page.evaluate(([info, action]) => {
      window.connectElgatoStreamDeckSocket(0, 'preview', 'registerPropertyInspector', info, action);
    }, [
      JSON.stringify({ application: { language: scene.lang }, novydeck: theme }),
      JSON.stringify({ context: 'preview', action: scene.action, payload: { settings: scene.settings || {} } }),
    ]);
    if (scene.face) {
      const image = `data:image/png;base64,${readFileSync(scene.face).toString('base64')}`;
      await page.evaluate((image) => window.sock.dispatchEvent(new MessageEvent('message', { data: JSON.stringify({ event: 'novydeckPreview', payload: { image } }) })), image);
    }
    await page.waitForTimeout(400);
    for (const selector of scene.click || []) await page.click(selector);
    const height = await page.evaluate(() => Math.ceil(document.body.getBoundingClientRect().height));
    await page.setViewportSize({ width: 520, height: Math.min(HIGH, Math.max(LOW, height)) });
    await page.waitForTimeout(150);
    await page.screenshot({ path: scene.out });
    await page.close();
  }));
  await browser.close();
})();
