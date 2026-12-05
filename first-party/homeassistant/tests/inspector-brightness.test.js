'use strict';
// node --test first-party/homeassistant/tests/inspector-brightness.test.js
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
const brightness = 'com.novydeck.homeassistant.brightness';
const presets = require('../../plugins/com.novydeck.homeassistant.sdPlugin/presets.js');
test('contrat luminosité pur : format strict, maintien hérité, pourcentage et mise en page', () => {
  assert.equal(presets.layout(brightness).brightnessCard, true);
  assert.equal(presets.layout(brightness).serviceCard, false);
  assert.deepEqual(presets.buildBrightnessSettings({}, 'light.salon', 'down'), { entity: 'light.salon', direction: 'down' });
  assert.deepEqual(presets.buildBrightnessSettings({ hold: false, data: 'old' }, 'light.salon', 'up'), { entity: 'light.salon', direction: 'up', hold: false });
  assert.equal(presets.buildBrightnessSettings({}, 'switch.salon', 'up'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon/extra', 'up'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'sideways'), null);
  assert.deepEqual(presets.brightnessPercent(lights[0]), { available: true, percent: 50, reason: 'ok' });
  assert.deepEqual(presets.brightnessPercent(lights[1]), { available: true, percent: 0, reason: 'off' });
  assert.equal(presets.brightnessPercent(lights[0], false).available, false);
});
const lights = [
  { id: 'light.salon', domain: 'light', name: 'Salon', state: 'on', brightness: 128 },
  { id: 'light.couloir', domain: 'light', name: 'Couloir', state: 'off' },
  { id: 'light.hs', domain: 'light', name: 'Hors service', state: 'unavailable' },
  { id: 'switch.bureau', domain: 'switch', name: 'Bureau', state: 'on' },
];

async function open(browser, { action = brightness, lang = 'fr', settings = {}, connected = true } = {}) {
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

test('inspecteur luminosité : rendu FR/EN, persistance, action héritée, hors ligne', { skip: !pw }, async t => {
  const browser = await pw.chromium.launch({ headless: true });
  t.after(() => browser.close());
  await t.test('FR : liste light.* filtrable, clic et direction enregistrés exactement', async () => {
    const { context, page, saved } = await open(browser);
    try {
      assert.equal(await page.locator('#brightnessCard').isVisible(), true);
      assert.equal(await page.locator('#serviceCard').isVisible(), false);
      assert.match(await page.locator('#brightnessCard').innerText(), /Clic.*1 %.*Maintien.*Relâchement/s);
      assert.deepEqual(await saved(), []);
      assert.deepEqual(await page.locator('#brightnessResults .result').count(), 3);
      assert.equal(await page.locator('#brightnessResults [data-id="light.hs"]').isDisabled(), true);
      await page.fill('#brightnessSearch', 'salon');
      assert.equal(await page.locator('#brightnessResults .result').count(), 1);
      await page.locator('#brightnessResults [data-id="light.salon"]').click();
      await page.selectOption('#brightnessDirection', 'down');
      assert.deepEqual(await saved(), [{ entity: 'light.salon', direction: 'up' }, { entity: 'light.salon', direction: 'down' }]);
      assert.match(await page.locator('#brightnessStatus').innerText(), /50 %/);
    } finally { await context.close(); }
  });
  await t.test('EN : ancienne touche sans réécriture à l’ouverture, direction seulement sur choix utilisateur', async () => {
    const settings = { entity: 'light.couloir', direction: 'down', hold: false };
    const { context, page, saved } = await open(browser, { lang: 'en', settings });
    try {
      assert.equal(await page.locator('#brightnessEntity').inputValue(), 'light.couloir');
      assert.equal(await page.locator('#brightnessDirection').inputValue(), 'down');
      assert.match(await page.locator('#brightnessCard').innerText(), /Click:.*Hold:.*Release:/s);
      assert.match(await page.locator('#brightnessStatus').innerText(), /0%/);
      assert.deepEqual(await saved(), []);
      await page.selectOption('#brightnessDirection', 'up');
      assert.deepEqual(await saved(), [{ entity: 'light.couloir', direction: 'up', hold: false }]);
    } finally { await context.close(); }
  });
  await t.test('hors ligne : valeurs conservées, aucune écriture à l’ouverture ni à la recherche', async () => {
    const settings = { entity: 'light.salon', direction: 'down' };
    const { context, page, saved } = await open(browser, { settings, connected: false });
    try {
      assert.equal(await page.locator('#brightnessEntity').inputValue(), settings.entity);
      assert.equal(await page.locator('#brightnessDirection').inputValue(), settings.direction);
      assert.match(await page.locator('#brightnessStatus').innerText(), /hors ligne/);
      await page.fill('#brightnessSearch', 'salon');
      assert.deepEqual(await saved(), []);
      assert.equal(await page.locator('#brightnessDirection').isDisabled(), true);
    } finally { await context.close(); }
  });
  await t.test('réponse de liste tardive après déconnexion : aucune écriture luminosité', async () => {
    const { context, page, saved } = await open(browser, { settings: { entity: 'light.salon', direction: 'down' } });
    try {
      await page.evaluate(lights => {
        window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'status', connected: false, code: 'st_reconnecting' } });
        window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'list', status: 'ok', entities: lights } });
      }, lights);
      assert.match(await page.locator('#brightnessStatus').innerText(), /hors ligne/);
      assert.equal(await page.locator('#brightnessDirection').isDisabled(), true);
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });
  await t.test('ancienne action service : carte et réglages intacts, sans écriture implicite', async () => {
    const { context, page, saved } = await open(browser, { action: 'com.novydeck.homeassistant.service', settings: { entity: 'light.salon', domain: 'light', service: 'turn_on', data: '' } });
    try {
      assert.equal(await page.locator('#brightnessCard').isVisible(), false);
      assert.equal(await page.locator('#serviceCard').isVisible(), true);
      assert.equal(await page.locator('#entity').inputValue(), 'light.salon');
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });
});
