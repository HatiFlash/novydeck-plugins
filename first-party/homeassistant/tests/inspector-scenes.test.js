'use strict';
// node --test first-party/homeassistant/tests/inspector-scenes.test.js
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const { pathToFileURL } = require('node:url');

function loadPlaywright() {
  const candidates = [
    process.env.PLAYWRIGHT_PATH,
    'playwright',
    '/root/.hermes/novy-bench/novydeck-site-0195/website/launch/node_modules/playwright',
  ].filter(Boolean);
  for (const c of candidates) {
    try { return require(c); } catch (_) {}
  }
  return null;
}

const pw = loadPlaywright();
const INSPECTOR_PATH = path.resolve(__dirname, '../../plugins/com.novydeck.homeassistant.sdPlugin/inspector.html');
const INSPECTOR_URL = pathToFileURL(INSPECTOR_PATH).href;
const SHOTS_DIR = process.env.HA_SCENES_SHOTS_DIR || '';

const SAMPLE_ENTITIES = [
  {
    id: 'light.salon',
    name: 'Salon principal',
    domain: 'light',
    state: 'on',
    effect_list: [
      'Lecture',
      "Soirée d'été",
      'Été',
      'Ete',
      'Cinéma',
      'Détente',
      'Aurore',
      'Océan',
      'Forêt',
      'Nuit calme',
      'Bougie',
      'Soleil',
      'Fête',
      'Arc-en-ciel',
    ],
  },
  {
    id: 'light.couloir',
    name: 'Couloir sans effets',
    domain: 'light',
    state: 'off',
  },
  {
    id: 'select.ambiance_salon',
    name: 'Ambiance salon',
    domain: 'select',
    state: 'Cinéma',
    options: ['Cinéma', 'Lecture', 'Soirée détente'],
  },
  {
    id: 'input_select.mode_maison',
    name: 'Mode maison',
    domain: 'input_select',
    state: 'Présent',
    options: ['Présent', 'Absent', 'Nuit'],
  },
  {
    id: 'scene.salon_soiree',
    name: 'Salon — Soirée',
    domain: 'scene',
    state: '2026-12-05T20:00:00+00:00',
  },
  {
    id: 'scene.salon_lecture',
    name: 'Salon — Lecture',
    domain: 'scene',
    state: '2026-12-05T19:00:00+00:00',
  },
  {
    id: 'scene.chambre_nuit',
    name: 'Chambre — Nuit',
    domain: 'scene',
    state: '2026-12-05T22:00:00+00:00',
  },
];

async function openInspector(browser, { action, settings = {}, lang = 'fr', connected = true, entities = SAMPLE_ENTITIES, statusCode = 'connected' }) {
  const context = await browser.newContext({ viewport: { width: 460, height: 860 } });
  const page = await context.newPage();
  await page.addInitScript(() => {
    window.__sent = [];
    window.__wsInstance = null;
    class MockWebSocket {
      constructor(url) {
        this.url = url;
        this.readyState = 1;
        window.__wsInstance = this;
        setTimeout(() => { if (this.onopen) this.onopen({}); }, 0);
      }
      send(raw) {
        try { window.__sent.push(JSON.parse(raw)); }
        catch (_) { window.__sent.push(raw); }
      }
      close() { this.readyState = 3; }
    }
    MockWebSocket.OPEN = 1;
    window.WebSocket = MockWebSocket;
    window.__push = (msg) => {
      if (window.__wsInstance && window.__wsInstance.onmessage) {
        window.__wsInstance.onmessage({ data: JSON.stringify(msg) });
      }
    };
  });

  await page.goto(INSPECTOR_URL);
  const ctxId = 'ctx-' + Math.random().toString(36).slice(2, 8);
  await page.evaluate(({ ctxId, action, settings, lang }) => {
    window.connectElgatoStreamDeckSocket(
      12345,
      'pi-uuid',
      'registerPropertyInspector',
      JSON.stringify({ application: { language: lang, version: '0.20.0' } }),
      JSON.stringify({ context: ctxId, action, payload: { settings } })
    );
  }, { ctxId, action, settings, lang });

  await page.waitForTimeout(30);
  await page.evaluate(({ ctxId, settings, connected, entities, statusCode }) => {
    window.__push({ event: 'didReceiveSettings', context: ctxId, payload: { settings } });
    window.__push({
      event: 'sendToPropertyInspector',
      context: ctxId,
      payload: { type: 'status', connected, hasToken: connected, code: statusCode, url: 'http://homeassistant.local:8123' },
    });
    if (connected) {
      window.__push({
        event: 'sendToPropertyInspector',
        context: ctxId,
        payload: { type: 'list', status: 'ok', entities },
      });
    } else {
      window.__push({
        event: 'sendToPropertyInspector',
        context: ctxId,
        payload: { type: 'list', status: 'error', message: 'Connexion Home Assistant indisponible.' },
      });
    }
  }, { ctxId, settings, connected, entities, statusCode });

  await page.waitForTimeout(30);

  const getSetSettings = () => page.evaluate(() => window.__sent.filter((m) => m && m.event === 'setSettings').map((m) => m.payload));
  return { context, page, ctxId, getSetSettings };
}

test('inspecteur scènes (Playwright DOM headless)', { skip: !pw }, async (t) => {
  const browser = await pw.chromium.launch({ headless: true });
  t.after(() => browser.close());

  if (SHOTS_DIR) fs.mkdirSync(SHOTS_DIR, { recursive: true });

  await t.test('lumière : scènes fusionnées, cible par option, segments masqués et seul choix actif', async () => {
    const entities = [
      { id: 'light.neon', name: 'Néon', domain: 'light', state: 'on', device_id: 'dev-neon', effect_list: ['Scene', 'Music'] },
      { id: 'select.neon_scene', name: 'Scènes néon', domain: 'select', state: 'unknown', device_id: 'dev-neon', options: ['Scene', 'Iceland blue', 'Glacier express'] },
      { id: 'input_select.mode_neon', name: 'Mode néon', domain: 'input_select', state: 'Scene', options: ['Fixe', 'Scene', 'Iceland blue', 'Glacier express'] },
      { id: 'light.other', name: 'Autre', domain: 'light', state: 'on', effect_list: ['Rainbow'] },
      { id: 'light.neon_segment_11', name: 'Néon Segment 11', domain: 'light', state: 'on' },
      { id: 'light.other_piece', name: 'Segment 12', domain: 'light', state: 'on' },
    ];
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scene', entities,
    });
    try {
      assert.deepEqual(await page.locator('#sceneResults .result').evaluateAll(els => els.map(e => e.dataset.id)), ['light.neon', 'light.other']);
      await page.locator('#sceneResults .result[data-id="light.neon"]').click();
      assert.deepEqual(await page.locator('#sceneChoice option').evaluateAll(els => els.map(e => e.value).filter(Boolean)),
        ['Fixe', 'Scene', 'Iceland blue', 'Glacier express', 'Music']);
      assert.equal(await page.locator('#sceneResults .result.on').count(), 1);
      assert.equal(await page.locator('#sceneResults .result[data-id="light.other"]').evaluate(el => getComputedStyle(el).backgroundColor), 'rgba(0, 0, 0, 0)');
      await page.selectOption('#sceneChoice', 'Iceland blue');
      assert.deepEqual((await getSetSettings()).at(-1), { kind: 'select_option', entity: 'input_select.mode_neon', option: 'Iceland blue' });
      await page.selectOption('#sceneChoice', 'Music');
      assert.deepEqual((await getSetSettings()).at(-1), { kind: 'light_effect', entity: 'light.neon', effect: 'Music' });
    } finally { await context.close(); }
  });

  await t.test('scene : trois sources (effets lumière, sélecteur, scène HA), filtre nom+id, accents préservés', async () => {
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scene',
      settings: {},
    });
    try {
      assert.equal(await page.locator('#sceneCard').isVisible(), true);
      assert.equal(await page.locator('#entitiesCard').isVisible(), false);
      assert.equal(await page.locator('#serviceCard').isVisible(), false);
      assert.equal(await page.locator('#autoCard').isVisible(), false);
      // Aucune sauvegarde implicite à l'ouverture
      assert.deepEqual(await getSetSettings(), []);

      // Vérifie les 3 libellés de source en français
      const kindTexts = await page.locator('#sceneKind option').allTextContents();
      assert.deepEqual(kindTexts, [
        'Effets de la lumière',
        "Scènes d'un sélecteur",
        'Scène Home Assistant',
      ]);

      // 1) Effets de la lumière : filtre par nom/id puis choix d'un effet avec accents
      await page.fill('#sceneSearch', 'salon');
      const lightBtns = await page.locator('#sceneResults .result').all();
      assert.equal(lightBtns.length, 1);
      await page.locator('#sceneResults .result').first().click();
      // Pas encore de sauvegarde tant que l'effet n'est pas choisi
      assert.deepEqual(await getSetSettings(), []);
      await page.selectOption('#sceneChoice', "Soirée d'été");
      let saved = await getSetSettings();
      assert.equal(saved.length, 1);
      assert.deepEqual(saved[0], {
        kind: 'light_effect',
        entity: 'light.salon',
        effect: "Soirée d'été",
      });
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '01-scene-light-effect.png'), fullPage: true });
      }

      // 2) Scènes d'un sélecteur : select.* et input_select.*, option avec accent
      await page.selectOption('#sceneKind', 'select_option');
      await page.fill('#sceneSearch', '');
      const selIds = await page.locator('#sceneResults .result').evaluateAll((els) => els.map((e) => e.dataset.id));
      assert.deepEqual(selIds, ['select.ambiance_salon', 'input_select.mode_maison']);
      await page.locator('#sceneResults .result[data-id="select.ambiance_salon"]').click();
      await page.selectOption('#sceneChoice', 'Cinéma');
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'select.ambiance_salon',
        option: 'Cinéma',
      });
      // input_select.* également couvert avec ses options réelles
      await page.locator('#sceneResults .result[data-id="input_select.mode_maison"]').click();
      await page.selectOption('#sceneChoice', 'Nuit');
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'input_select.mode_maison',
        option: 'Nuit',
      });
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '02-scene-select-option.png'), fullPage: true });
      }

      // 3) Scène Home Assistant : sélection explicite scene.*
      await page.selectOption('#sceneKind', 'scene');
      await page.fill('#sceneSearch', 'lecture');
      const scIds = await page.locator('#sceneResults .result').evaluateAll((els) => els.map((e) => e.dataset.id));
      assert.deepEqual(scIds, ['scene.salon_lecture']);
      await page.locator('#sceneResults .result[data-id="scene.salon_lecture"]').click();
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'scene',
        entity: 'scene.salon_lecture',
      });
      assert.equal('effect' in saved.at(-1), false);
      assert.equal('option' in saved.at(-1), false);
    } finally {
      await context.close();
    }
  });

  await t.test('scenes_folder : limites 12/page et 200, lumière, scènes explicites et préfixe littéral', async () => {
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scenes_folder',
      settings: {},
    });
    try {
      assert.equal(await page.locator('#sceneCard').isVisible(), true);
      const limitsText = await page.locator('#sceneFolderLimits').textContent();
      assert.match(limitsText, /12/);
      assert.match(limitsText, /200/);
      assert.deepEqual(await getSetSettings(), []);

      // Lumière avec 14 effets -> 2 pages de 12
      await page.locator('#sceneResults .result[data-id="light.salon"]').click();
      let saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), { kind: 'light_effect', entity: 'light.salon' });
      const previewText = await page.locator('#scenePreview').textContent();
      assert.match(previewText, /14/);
      assert.match(previewText, /2/);
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '03-scenes-folder-light.png'), fullPage: true });
      }

      // Lumière sans effect_list -> explication, pas d'enregistrement implicite
      const beforeCount = saved.length;
      await page.locator('#sceneResults .result[data-id="light.couloir"]').click();
      saved = await getSetSettings();
      assert.equal(saved.length, beforeCount);
      const msg = await page.locator('#sceneStatusMsg').textContent();
      assert.ok(msg.trim().length > 10, 'explication attendue si effect_list absent');

      // Mode scène : sélection explicite multi-scènes
      await page.selectOption('#sceneKind', 'scene');
      assert.equal(await page.locator('#sceneFolderModeField').isVisible(), true);
      await page.locator('#sceneResults .result[data-id="scene.salon_soiree"]').click();
      await page.locator('#sceneResults .result[data-id="scene.salon_lecture"]').click();
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'scene',
        entities: ['scene.salon_soiree', 'scene.salon_lecture'],
      });
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '04-scenes-folder-explicit.png'), fullPage: true });
      }

      // Mode préfixe littéral
      await page.locator('#sceneModePrefix').check({ force: true });
      await page.fill('#scenePrefix', 'scene.salon_');
      await page.locator('#scenePrefix').dispatchEvent('change');
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'scene',
        prefix: 'scene.salon_',
      });
      const prefPreview = await page.locator('#scenePreview').textContent();
      assert.match(prefPreview, /2/);
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '05-scenes-folder-prefix.png'), fullPage: true });
      }
    } finally {
      await context.close();
    }
  });

  await t.test('cache / connexion indisponible : préserve valeur existante, affiche explication, zéro sauvegarde implicite', async () => {
    const existing = { kind: 'light_effect', entity: 'light.salon', effect: "Soirée d'été" };
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scene',
      settings: existing,
      connected: false,
      entities: [],
      statusCode: 'reconnecting',
    });
    try {
      assert.equal(await page.locator('#sceneKind').inputValue(), 'light_effect');
      assert.equal(await page.locator('#sceneEntityReadout').inputValue(), 'light.salon');
      assert.equal(await page.locator('#sceneChoice').inputValue(), "Soirée d'été");
      const warn = await page.locator('#sceneStatusMsg').textContent();
      assert.ok(warn.trim().length > 10, 'explication attendue hors ligne');
      assert.deepEqual(await getSetSettings(), []);
      if (SHOTS_DIR) {
        await page.screenshot({ path: path.join(SHOTS_DIR, '06-scene-offline-preserved.png'), fullPage: true });
      }
    } finally {
      await context.close();
    }
  });

  await t.test('non-régression : ancienne touche Toggle et Call service avancée inchangées', async () => {
    const oldToggle = {
      entity: 'light.salon',
      command: 'toggle',
      domain: 'light',
      service: 'toggle',
      data: '{}',
      refresh: 10,
    };
    const tog = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.toggle',
      settings: oldToggle,
    });
    try {
      assert.equal(await tog.page.locator('#sceneCard').isVisible(), false);
      assert.equal(await tog.page.locator('#entitiesCard').isVisible(), true);
      assert.equal(await tog.page.locator('#serviceCard').isVisible(), true);
      assert.equal(await tog.page.locator('#entity').inputValue(), 'light.salon');
      assert.equal(await tog.page.locator('#preset').inputValue(), 'toggle');
      assert.deepEqual(await tog.getSetSettings(), []);
    } finally {
      await tog.context.close();
    }

    const oldService = {
      entity: 'light.salon',
      domain: 'light',
      service: 'turn_on',
      data: '{"transition": 2}',
      refresh: 15,
    };
    const svc = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.service',
      settings: oldService,
    });
    try {
      assert.equal(await svc.page.locator('#sceneCard').isVisible(), false);
      assert.equal(await svc.page.locator('#advancedFields').isVisible(), true);
      assert.equal(await svc.page.locator('#domain').inputValue(), 'light');
      assert.equal(await svc.page.locator('#service').inputValue(), 'turn_on');
      assert.equal(await svc.page.locator('#data').inputValue(), '{"transition": 2}');
      assert.deepEqual(await svc.getSetSettings(), []);
    } finally {
      await svc.context.close();
    }
  });

  await t.test('scenes_folder : source select/input_select, favoris cochés, ordre conservé et modes d’affichage', async () => {
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scenes_folder',
      settings: {},
    });
    try {
      await page.selectOption('#sceneKind', 'select_option');
      await page.locator('#sceneResults .result[data-id="input_select.mode_maison"]').click();
      let saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'input_select.mode_maison',
      });
      assert.equal(await page.locator('#sceneFavoritesBox').isVisible(), true);
      const modeTexts = await page.locator('#sceneFavoritesMode option').allTextContents();
      assert.deepEqual(modeTexts, ['Tout', 'Favoris en premier', 'Favoris uniquement']);

      // Cocher Nuit puis Présent, puis remonter Présent en premier
      await page.locator('#sceneFavAvailable input[data-value="Nuit"]').check();
      await page.locator('#sceneFavAvailable input[data-value="Présent"]').check();
      await page.locator('#sceneFavOrder [data-value="Présent"] [data-move="up"]').click();
      await page.selectOption('#sceneFavoritesMode', 'favorites_first');
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'input_select.mode_maison',
        favorites: ['Présent', 'Nuit'],
        favorites_mode: 'favorites_first',
      });

      // Basculer en « Favoris uniquement » -> aperçu réduit à 2 éléments
      await page.selectOption('#sceneFavoritesMode', 'favorites_only');
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'input_select.mode_maison',
        favorites: ['Présent', 'Nuit'],
        favorites_mode: 'favorites_only',
      });
      assert.match(await page.locator('#scenePreview').textContent(), /2/);

      // Vider les favoris -> revient à Tout et nettoie les champs favoris
      await page.locator('#sceneFavClear').click();
      saved = await getSetSettings();
      assert.deepEqual(saved.at(-1), {
        kind: 'select_option',
        entity: 'input_select.mode_maison',
      });
    } finally {
      await context.close();
    }
  });

  await t.test('scenes_folder : favoris préservés hors ligne sans écriture implicite', async () => {
    const existing = {
      kind: 'select_option',
      entity: 'input_select.mode_maison',
      favorites: ['Nuit', 'Présent'],
      favorites_mode: 'favorites_only',
    };
    const { context, page, getSetSettings } = await openInspector(browser, {
      action: 'com.novydeck.homeassistant.scenes_folder',
      settings: existing,
      connected: false,
      entities: [],
      statusCode: 'reconnecting',
    });
    try {
      assert.equal(await page.locator('#sceneFavoritesBox').isVisible(), true);
      assert.equal(await page.locator('#sceneFavoritesMode').inputValue(), 'favorites_only');
      assert.equal(await page.locator('#sceneFavoritesMode').isDisabled(), true);
      assert.equal(await page.locator('#sceneFavOrder > div').count(), 2);
      assert.deepEqual(await getSetSettings(), []);
    } finally {
      await context.close();
    }
  });
});
