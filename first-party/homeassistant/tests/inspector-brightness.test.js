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
  assert.deepEqual(presets.BRIGHTNESS_MODES, ['keep', 'white']);
  assert.deepEqual(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', ''), { entity: 'light.salon', direction: 'up' });
  assert.deepEqual(presets.buildBrightnessSettings({ hold: false }, 'light.salon', 'up', 'white', ''), { entity: 'light.salon', direction: 'up', hold: false, mode: 'white' });
  assert.deepEqual(presets.buildBrightnessSettings({ hold: false }, 'light.salon', 'down', 'white', '3200'), { entity: 'light.salon', direction: 'down', hold: false, mode: 'white', kelvin: 3200 });
  assert.deepEqual(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', '', '5'), { entity: 'light.salon', direction: 'up', step: 5 });
  assert.deepEqual(presets.buildBrightnessSettings({ step: 5 }, 'light.salon', 'down'), { entity: 'light.salon', direction: 'down', step: 5 });
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', '', '0'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', '', '26'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', '', '2.5'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'keep', '', 'abc'), null);
  assert.deepEqual(presets.buildBrightnessSettings({ mode: 'white', kelvin: 3200 }, 'light.salon', 'down', 'keep', '3200'), { entity: 'light.salon', direction: 'down' });
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'invalid', ''), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'white', 'abc'), null);
  assert.equal(presets.buildBrightnessSettings({}, 'light.salon', 'up', 'white', '500'), null);
  assert.deepEqual(presets.lightColorTempInfo(lights[0]), { known: true, supported: true, min: 2200, max: 6500, current: null });
  assert.deepEqual(presets.lightColorTempInfo(lights[1]), { known: true, supported: false, min: null, max: null, current: null });
});
const lights = [
  { id: 'light.salon', domain: 'light', name: 'Salon', state: 'on', brightness: 128, supported_color_modes: ['color_temp', 'rgb'], min_color_temp_kelvin: 2200, max_color_temp_kelvin: 6500 },
  { id: 'light.couloir', domain: 'light', name: 'Couloir', state: 'off', supported_color_modes: ['rgb'] },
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
      assert.match(await page.locator('#brightnessCard').innerText(), /Clic.*pas réglable.*Maintien.*Relâchement/s);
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
  await t.test('FR : mode blanc, température (K), préservation des réglages et lumière sans color_temp', async () => {
    const { context, page, saved } = await open(browser, { settings: { entity: 'light.salon', direction: 'up', hold: false } });
    try {
      assert.equal(await page.locator('#brightnessMode').inputValue(), 'keep');
      assert.equal(await page.locator('#brightnessKelvinField').isVisible(), false);
      assert.deepEqual(await saved(), []);
      await page.selectOption('#brightnessMode', 'white');
      assert.equal(await page.locator('#brightnessKelvinField').isVisible(), true);
      await page.fill('#brightnessKelvin', '3200');
      await page.locator('#brightnessKelvin').dispatchEvent('change');
      await page.selectOption('#brightnessDirection', 'down');
      assert.deepEqual(await saved(), [
        { entity: 'light.salon', direction: 'up', hold: false, mode: 'white' },
        { entity: 'light.salon', direction: 'up', hold: false, mode: 'white', kelvin: 3200 },
        { entity: 'light.salon', direction: 'down', hold: false, mode: 'white', kelvin: 3200 },
      ]);
      // Sélection d'une lumière ne supportant pas color_temp : avertissement affiché.
      await page.locator('#brightnessResults [data-id="light.couloir"]').click();
      assert.equal(await page.locator('#brightnessColorTempWarn').isVisible(), true);
      assert.match(await page.locator('#brightnessColorTempWarn').innerText(), /température|blanc/i);
    } finally { await context.close(); }
  });
  await t.test('EN : chargement d’une touche mode blanc sans réécriture automatique', async () => {
    const settings = { entity: 'light.salon', direction: 'up', hold: false, mode: 'white', kelvin: 3500 };
    const { context, page, saved } = await open(browser, { lang: 'en', settings });
    try {
      assert.equal(await page.locator('#brightnessMode').inputValue(), 'white');
      assert.equal(await page.locator('#brightnessKelvinField').isVisible(), true);
      assert.equal(await page.locator('#brightnessKelvin').inputValue(), '3500');
      assert.match(await page.locator('#brightnessMode').innerText(), /Keep current mode/);
      assert.match(await page.locator('#brightnessMode').innerText(), /White/);
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });
  await t.test('FR : pas de clic (1..25), anciennes touches non réécrites et validation bornée', async () => {
    const { context, page, saved } = await open(browser, { settings: { entity: 'light.salon', direction: 'up' } });
    try {
      assert.equal(await page.locator('#brightnessStep').inputValue(), '1');
      assert.deepEqual(await saved(), []);
      await page.fill('#brightnessStep', '5');
      await page.locator('#brightnessStep').dispatchEvent('change');
      assert.deepEqual(await saved(), [{ entity: 'light.salon', direction: 'up', step: 5 }]);
      await page.fill('#brightnessStep', '26');
      await page.locator('#brightnessStep').dispatchEvent('change');
      assert.notEqual(await page.locator('#brightnessStepError').innerText(), '');
      assert.deepEqual(await saved(), [{ entity: 'light.salon', direction: 'up', step: 5 }]);
    } finally { await context.close(); }
  });
});
