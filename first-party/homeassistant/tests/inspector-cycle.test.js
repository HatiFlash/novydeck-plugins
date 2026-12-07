'use strict';
// node --test first-party/homeassistant/tests/inspector-cycle.test.js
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
const cycleAction = 'com.novydeck.homeassistant.cycle';
const presets = require('../../plugins/com.novydeck.homeassistant.sdPlugin/presets.js');

const entities = [
  { id: 'select.neon_scene', domain: 'select', name: 'Néons scène', state: 'unknown', options: ['Fixe', 'Iceland blue', 'Neon world', 'Rainbow'] },
  { id: 'input_select.mode_neon', domain: 'input_select', name: 'Mode néon', state: 'Iceland blue', options: ['Fixe', 'Iceland blue', 'Sunset'] },
  { id: 'select.hs', domain: 'select', name: 'Sélecteur HS', state: 'unavailable', options: ['A', 'B'] },
  { id: 'light.ecran_pc', domain: 'light', name: 'Écran PC', state: 'on', effect_list: ['Aurora', 'Party', 'Sunset'] },
  { id: 'script.veilleuse_anneau', domain: 'script', name: 'Veilleuse anneau', state: 'off' },
  { id: 'scene.salon_soiree', domain: 'scene', name: 'Salon soirée', state: 'scening' },
  { id: 'scene.hs', domain: 'scene', name: 'Scène HS', state: 'unavailable' },
];

test('contrat cycle pur : mise en page, sources, limite 200 et préservation des autres réglages', () => {
  const L = presets.layout(cycleAction);
  assert.equal(L.cycleCard, true);
  assert.equal(L.colorTempCard, false);
  assert.equal(L.brightnessCard, false);
  assert.equal(L.sceneCard, false);
  assert.equal(L.serviceCard, false);

  assert.deepEqual(
    presets.cycleAvailableItems('select', 'select.neon_scene', entities).map(x => x.value),
    ['Fixe', 'Iceland blue', 'Neon world', 'Rainbow']
  );
  assert.deepEqual(
    presets.cycleAvailableItems('light_effects', 'light.ecran_pc', entities).map(x => x.value),
    ['Aurora', 'Party', 'Sunset']
  );
  assert.deepEqual(
    presets.cycleAvailableItems('scripts_scenes', '', entities).map(x => x.value),
    ['scene.salon_soiree', 'script.veilleuse_anneau']
  );
  assert.deepEqual(presets.cycleAvailableItems('select', 'select.hs', entities), []);

  // Plafond 200 éléments
  const many = Array.from({ length: 240 }, (_, i) => `Theme ${i}`);
  const bigEnt = [{ id: 'select.big', domain: 'select', state: 'Theme 0', options: many }];
  assert.equal(presets.cycleAvailableItems('select', 'select.big', bigEnt).length, 200);

  // Sauvegarde sans écraser les autres réglages
  const prev = { custom_note: 'keep-me', extra: 42 };
  const built = presets.buildCycleSettings(prev, 'select', 'select.neon_scene', ['Neon world', 'Fixe'], 'random', false);
  assert.deepEqual(built, {
    custom_note: 'keep-me',
    extra: 42,
    source: 'select',
    entity: 'select.neon_scene',
    items: ['Neon world', 'Fixe'],
    mode: 'random',
    wrap: false,
  });

  // Validations
  assert.equal(presets.buildCycleSettings({}, 'select', 'light.ecran_pc', null, 'next', true), null);
  assert.equal(presets.buildCycleSettings({}, 'light_effects', 'select.neon_scene', null, 'next', true), null);
  assert.equal(presets.buildCycleSettings({}, 'select', 'select.neon_scene', [], 'next', true), null);
  assert.equal(presets.buildCycleSettings({}, 'scripts_scenes', '', ['light.ecran_pc'], 'next', true), null);
  assert.deepEqual(
    presets.buildCycleSettings({ custom: 1 }, 'scripts_scenes', '', ['script.veilleuse_anneau', 'scene.salon_soiree'], 'prev', true),
    { custom: 1, source: 'scripts_scenes', items: ['script.veilleuse_anneau', 'scene.salon_soiree'], mode: 'prev', wrap: true }
  );
});

async function open(browser, { action = cycleAction, lang = 'fr', settings = {}, connected = true } = {}) {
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
  await page.evaluate(({ settings, connected, entities }) => {
    window.push({ event: 'didReceiveSettings', context: 'key-1', payload: { settings } });
    window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'status', connected, hasToken: connected, code: connected ? 'connected' : 'st_reconnecting' } });
    window.push({ event: 'sendToPropertyInspector', context: 'key-1', payload: { type: 'list', status: connected ? 'ok' : 'error', entities: connected ? entities : [] } });
  }, { settings, connected, entities });
  const saved = () => page.evaluate(() => window.sent.filter(m => m.event === 'setSettings').map(m => m.payload));
  return { context, page, saved };
}

test('inspecteur cycle : sélection, recherche, ordre, modes et préservation des réglages', { skip: !pw }, async t => {
  const browser = await pw.chromium.launch({ headless: true });
  t.after(() => browser.close());

  await t.test('FR : sélection select.neon_scene (state unknown), décochage, réordonnancement et sauvegarde', async () => {
    const { context, page, saved } = await open(browser, { settings: { custom_meta: 'preserve' } });
    try {
      assert.equal(await page.locator('#cycleCard').isVisible(), true);
      assert.equal(await page.locator('#tempCard').isVisible(), false);
      assert.equal(await page.locator('#serviceCard').isVisible(), false);
      assert.deepEqual(await saved(), []);
      assert.equal(await page.locator('#cycleEntityResults [data-id="select.hs"]').isDisabled(), true);
      assert.equal(await page.locator('#cycleEntityResults [data-id="select.neon_scene"]').isDisabled(), false);

      // Choix de select.neon_scene -> tout sélectionné par défaut (items omis)
      await page.locator('#cycleEntityResults [data-id="select.neon_scene"]').click();
      assert.equal(await page.locator('#cycleSelected > div').count(), 4);

      // Filtrage recherche sur les éléments
      await page.fill('#cycleItemSearch', 'iceland');
      assert.equal(await page.locator('#cycleAvailable label').count(), 1);
      await page.fill('#cycleItemSearch', '');

      // Décocher 'Rainbow' -> liste explicite sauvegardée
      await page.locator('#cycleAvailable input[data-value="Rainbow"]').uncheck();
      // Monter 'Neon world' (index 2 -> 1)
      await page.locator('#cycleSelected [data-value="Neon world"] [data-move="up"]').click();
      // Mode aléatoire + wrap false
      await page.selectOption('#cycleMode', 'random');
      await page.uncheck('#cycleWrap');

      const writes = await saved();
      const last = writes[writes.length - 1];
      assert.deepEqual(last, {
        custom_meta: 'preserve',
        source: 'select',
        entity: 'select.neon_scene',
        items: ['Fixe', 'Neon world', 'Iceland blue'],
        mode: 'random',
        wrap: false,
      });
    } finally { await context.close(); }
  });

  await t.test('source scripts_scenes et mode hors ligne sans écriture', async () => {
    const initial = { source: 'scripts_scenes', items: ['script.veilleuse_anneau', 'scene.salon_soiree'], mode: 'prev', wrap: true, extra: 'ok' };
    const { context, page, saved } = await open(browser, { lang: 'en', settings: initial, connected: false });
    try {
      assert.equal(await page.locator('#cycleSource').inputValue(), 'scripts_scenes');
      assert.equal(await page.locator('#cycleEntityBox').isVisible(), false);
      assert.equal(await page.locator('#cycleSource').isDisabled(), true);
      assert.equal(await page.locator('#cycleMode').isDisabled(), true);
      assert.equal(await page.locator('#cycleWrap').isDisabled(), true);
      assert.match(await page.locator('#cycleStatus').innerText(), /offline/i);
      assert.deepEqual(await saved(), []);
    } finally { await context.close(); }
  });
});
