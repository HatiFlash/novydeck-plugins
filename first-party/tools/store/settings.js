// Photographie les vraies pages de réglages des plugins, hors ligne, dans une fenêtre de la
// taille de celle de NovyDeck. Usage : node settings.js pages.json
const { chromium } = require('playwright');
const { readFileSync } = require('fs');
const { pathToFileURL } = require('url');
const path = require('path');

const pages = JSON.parse(readFileSync(process.argv[2], 'utf8'));
// Aucun service n'est contacté : la page reçoit les réponses d'exemple de la scène.
const socket = (messages) => {
  window.WebSocket = class {
    static OPEN = 1;
    constructor() {
      this.readyState = 1;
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
    await page.setViewportSize({ width: 520, height: scene.height || 560 });
    await page.addInitScript(socket, scene.messages || []);
    await page.goto(pathToFileURL(path.join(scene.folder, scene.page || 'inspector.html')).href);
    await page.evaluate(([info, action]) => {
      window.connectElgatoStreamDeckSocket(0, 'preview', 'registerPropertyInspector', info, action);
    }, [
      JSON.stringify({ application: { language: scene.lang } }),
      JSON.stringify({ context: 'preview', action: scene.action, payload: { settings: scene.settings || {} } }),
    ]);
    await page.waitForTimeout(400);
    for (const selector of scene.click || []) await page.click(selector);
    if (scene.scroll) await page.evaluate((y) => window.scrollTo(0, y), scene.scroll);
    await page.waitForTimeout(150);
    await page.screenshot({ path: scene.out });
    await page.close();
  }));
  await browser.close();
})();
