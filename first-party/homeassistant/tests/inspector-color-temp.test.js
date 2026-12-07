'use strict';
// node --test first-party/homeassistant/tests/inspector-color-temp.test.js
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

function loadPlaywright() {
  for (const candidate of [process.env.PLAYWRIGHT_PATH, 'playwright', '/root/.hermes/novy-bench/novydeck-site-0195/website/launch/node_modules/playwright'].filter(Boolean)) {
    try { return require(candidate); } catch (_) {}
  }
  return null;
}
const pw = loadPlaywright();
const url = pathToFileURL(path.resolve(__dirname, '../../plugins/com.novydeck.homeassistant.sdPlugin/inspector.html')).href;
const colorTemp = 'com.novydeck.homeassistant.color_temp';
const presets = require('../../plugins/com.novydeck.homeassistant.sdPlugin/presets.js');

const lights = [
  { id: 'light.plafonnier', domain: 'light', name: 'Plafonnier', state: 'on', color_temp_kelvin: 4000, supported_color_modes: ['color_temp', 'rgb'], min_color_temp_kelvin: 2200, max_color_temp_kelvin: 6500 },
  { id: 'light.ecran_pc', domain: 'light', name: 'Écran PC', state: 'on', supported_color_modes: ['color_temp', 'rgb'], min_color_temp_kelvin: 2000, max_color_temp_kelvin: 9000 },
  { id: 'light.legacy', domain: 'light', name: 'Lampe sans modes', state: 'off' },
  { id: 'light.rgb_only', domain: 'light', name: 'Bande RGB', state: 'on', supported_color_modes: ['rgb'] },
  { id: 'light.hs', domain: 'light', name: 'Hors service', state: 'unavailable', supported_color_modes: ['color_temp'] },
  { id: 'switch.bureau', domain: 'switch', name: 'Bureau', state: 'on' },
];

test('contrat température pur : mise en page, pas défaut 100 K, maintien et validation', () => {
  assert.equal(presets.layout(colorTemp).colorTempCard, true);
  assert.equal(presets.layout(colorTemp).brightnessCard, false);
  assert.equal(presets.layout(colorTemp).serviceCard, false);
  assert.equal(presets.COLOR_TEMP_DEFAULT_STEP, 100);
  assert.deepEqual(presets.buildColorTempSettings({}, 'light.plafonnier', 'up'), { entity: 'light.plafonnier', direction: 'up', step: 100 });
  assert.deepEqual(presets.buildColorTempSettings({}, 'light.plafonnier', 'down', '200', false), { entity: 'light.plafonnier', direction: 'down', step: 200, hold: false });
  assert.deepEqual(presets.buildColorTempSettings({ hold: false, min_k: 2200, max_k: 6500 }, 'light.plafonnier', 'up', '150', true), { entity: 'light.plafonnier', direction: 'up', step: 150, min_k: 2200, max_k: 6500 });
  assert.equal(presets.buildColorTempSettings({}, 'switch.bureau', 'up', 100, true), null);
  assert.equal(presets.buildColorTempSettings({}, 'light.plafonnier', 'sideways', 100, true), null);
  assert.equal(presets.buildColorTempSettings({}, 'light.plafonnier', 'up', 40, true), null);
  assert.equal(presets.buildColorTempSettings({}, 'light.plafonnier', 'up', 1200, true), null);
  assert.equal(presets.buildColorTempSettings({}, 'light.plafonnier', 'up', 'abc', true), null);
});

async function open(browser, { action = colorTemp, lang = 'fr', settings = {}, connected = true } = {}) {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.addInitScript(() => {
    window.sent = [];
    class MockWebSocket {
      constructor() { this.readyState = 1; window.sock = this; setTimeout(() => this.onopen?.({}), 0); }
      send(message) { window.sent.push(JSON.parse(message)); }
    }
    MockWebSocket.OPEN = 1;
    window.WebSocket = MockWebSocket;
    window.push = (message) => window.sock.onmessage({ data: JSON.stringify(message) });
  });
  await page.goto(url);
  await page.evaluate(({ action, lang, settings }) => {
    window.connectElgatoStreamDeckSocket(12345, 'pi-id', 'registerPropertyInspector', JSON.stringify({ application: { language: lang } }), JSON.stringify({ context: 'key-1', action, payload: { settings } }));
  }, { action, lang, settings });
  await page.waitForFunction(() => window.sock?.onmessage);
  await page.evaluate(({ settings, connected, lights }) => {
    window.push({ event: 'didReceiveSettings', context: 'key-1', payload: { settings } });
    window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'status', connected, hasToken: connected, code: connected ? 'connected' : 'st_reconnecting' } });
    window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'list', status: connected ? 'ok' : 'error', entities: connected ? lights : [] } });
  }, { settings, connected, lights });
  const saved = () => page.evaluate(() => window.sent.filter(m => m.event === 'setSettings').map(m => m.payload));
  return { context, page, saved };
}

test('inspecteur température : filtrage color_temp, pas, maintien, FR/EN et hors ligne', { skip: !pw }, async t => {
  const browser = await pw.chromium.launch({ headless: true });
  t.after(() => browser.close());

  await t.test('FR : filtre light.* color_temp (+ fallback sans métadonnée), pas défaut 100 K, direction et maintien', async () => {
    const { context, page, saved } = await open(browser);
    try {
      assert.equal(await page.locator('#tempCard').isVisible(), true);
      assert.equal(await page.locator('#brightnessCard').isVisible(), false);
      assert.equal(await page.locator('#serviceCard').isVisible(), false);
      assert.deepEqual(await saved(), []);
      // Plafonnier, Écran PC, Lampe sans modes, Hors service (4) ; Bande RGB et switch.bureau exclus.
      assert.equal(await page.locator('#tempResults .result').count(), 4);
      assert.equal(await page.locator('#tempResults [data-id="light.rgb_only"]').count(), 0);
      assert.equal(await page.locator('#tempResults [data-id="light.hs"]').isDisabled(), true);
      assert.equal(await page.locator('#tempStep').inputValue(), '100');
      assert.equal(await page.locator('#tempHold').isChecked(), true);
      await page.locator('#tempResults [data-id="light.plafonnier"]').click();
      assert.match(await page.locator('#tempStatus').innerText(), /4000 K.*2200–6500 K/);
      await page.selectOption('#tempDirection', 'down');
      await page.fill('#tempStep', '200');
      await page.uncheck('#tempHold');
      assert.deepEqual(await saved(), [
        { entity: 'light.plafonnier', direction: 'up', step: 100 },
        { entity: 'light.plafonnier', direction: 'down', step: 100 },
        { entity: 'light.plafonnier', direction: 'down', step: 200 },
        { entity: 'light.plafonnier', direction: 'down', step: 200, hold: false },
      ]);
    } finally { await context.close(); }
  });

  await t.test('EN : chargement sans réécriture et validation pas invalide', async () => {
    const settings = { entity: 'light.ecran_pc', direction: 'down', step: 250, hold: false };
    const { context, page, saved } = await open(browser, { lang: 'en', settings });
    try {
      assert.equal(await page.locator('#tempEntity').inputValue(), 'light.ecran_pc');
      assert.equal(await page.locator('#tempDirection').inputValue(), 'down');
      assert.equal(await page.locator('#tempStep').inputValue(), '250');
      assert.equal(await page.locator('#tempHold').isChecked(), false);
      assert.match(await page.locator('#tempStatus').innerText(), /2000–9000 K/);
      assert.deepEqual(await saved(), []);
      await page.fill('#tempStep', '25');
      await page.locator('#tempStep').dispatchEvent('change');
      assert.match(await page.locator('#tempStepError').innerText(), /50 and 1000/);
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });

  await t.test('hors ligne : préservation des réglages, champs désactivés et aucune écriture', async () => {
    const settings = { entity: 'light.plafonnier', direction: 'up', step: 150 };
    const { context, page, saved } = await open(browser, { settings, connected: false });
    try {
      assert.equal(await page.locator('#tempEntity').inputValue(), 'light.plafonnier');
      assert.equal(await page.locator('#tempDirection').inputValue(), 'up');
      assert.equal(await page.locator('#tempStep').inputValue(), '150');
      assert.equal(await page.locator('#tempDirection').isDisabled(), true);
      assert.equal(await page.locator('#tempStep').isDisabled(), true);
      assert.equal(await page.locator('#tempHold').isDisabled(), true);
      assert.match(await page.locator('#tempStatus').innerText(), /hors ligne/);
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });
});
