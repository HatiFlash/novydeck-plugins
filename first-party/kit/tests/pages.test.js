'use strict';
// node --test first-party/kit/tests/pages.test.js
// Ouvre la vraie page de réglages de chaque action, dans les deux langues, sans réseau.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

function loadPlaywright() {
  for (const candidate of [process.env.PLAYWRIGHT_PATH, 'playwright'].filter(Boolean)) {
    try { return require(candidate); } catch (_) {}
  }
  return null;
}
const pw = loadPlaywright();
const plugins = path.resolve(__dirname, '../../plugins');
const pages = fs.readdirSync(plugins).flatMap(folder => {
  const manifest = JSON.parse(fs.readFileSync(path.join(plugins, folder, 'manifest.json'), 'utf8'));
  return manifest.Actions.filter(a => a.PropertyInspectorPath).map(a => ({ folder, action: a.UUID, page: a.PropertyInspectorPath }));
});

const fakeSocket = () => {
  window.sent = [];
  window.WebSocket = class {
    static OPEN = 1;
    constructor() { this.readyState = 1; setTimeout(() => this.onopen?.(), 0); }
    send(raw) { window.sent.push(JSON.parse(raw)); }
    close() {}
  };
};
async function open(browser, { folder, action, page: file }, language, settings = {}) {
  const page = await browser.newPage({ viewport: { width: 420, height: 560 } });
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.addInitScript(fakeSocket);
  await page.goto(pathToFileURL(path.join(plugins, folder, file)).href);
  await page.evaluate(([info, actionInfo]) => window.connectElgatoStreamDeckSocket(1, 'pi', 'registerPropertyInspector', info, actionInfo),
    [JSON.stringify({ application: { language } }), JSON.stringify({ context: 'key', action, payload: { settings } })]);
  await page.waitForTimeout(60);
  return { page, errors };
}
const saved = page => page.evaluate(() => window.sent.filter(m => m.event === 'setSettings').map(m => m.payload));
const find = action => pages.find(p => p.action === 'com.novydeck.' + action);

test('pages de réglages', { skip: pw ? false : 'Playwright absent' }, async t => {
  const browser = await pw.chromium.launch();
  t.after(() => browser.close());

  for (const entry of pages) for (const language of ['fr', 'en']) await t.test(`${entry.action} (${language})`, async () => {
    const { page, errors } = await open(browser, entry, language);
    try {
      assert.deepEqual(errors, []);
      const seen = await page.evaluate(() => ({
        title: document.querySelector('.k-head h1')?.textContent,
        wide: document.documentElement.scrollWidth - innerWidth,
        blank: [...document.querySelectorAll('[data-i18n]')].filter(e => !e.textContent && e.getClientRects().length).map(e => e.dataset.i18n),
        bare: [...document.querySelectorAll('select')].filter(s => !s.closest('.k-pick')).length,
      }));
      assert.ok(seen.title, 'un titre');
      assert.ok(seen.wide <= 0, `déborde de ${seen.wide} px à la largeur minimale`);
      assert.deepEqual(seen.blank, [], 'textes sans traduction');
      assert.equal(seen.bare, 0, 'listes non habillées');
      assert.deepEqual(await saved(page), [], 'rien n’est enregistré à l’ouverture');
    } finally { await page.close(); }
  });

  await t.test('une liste habillée enregistre le choix, au clic comme au clavier', async () => {
    const { page } = await open(browser, find('nvidia.effect'), 'fr', { effect: 'background_blur', mode: 'toggle' });
    await page.locator('.k-seg div', { hasText: 'Toujours éteindre' }).click();
    assert.deepEqual((await saved(page)).at(-1), { effect: 'background_blur', mode: 'off' });
    await page.locator('.k-btn').first().click();
    await page.keyboard.type('regard');
    await page.keyboard.press('Enter');
    assert.equal((await saved(page)).at(-1).effect, 'eye_contact');
    assert.equal(await page.locator('.k-list').count(), 0);
    await page.close();
  });

  await t.test('Euro Truck : une touche choisie est gardée, Échap annule, changer de commande revient au jeu', async () => {
    const { page } = await open(browser, find('eurotruck.lights'), 'fr', { command: 'beacon' });
    const pick = page.locator('#pick');
    await pick.click();
    await page.keyboard.press('Escape');
    assert.deepEqual(await saved(page), []);
    await pick.click();
    await page.keyboard.press('Control+L');
    assert.deepEqual((await saved(page)).at(-1), { command: 'beacon', keys: ['ControlLeft', 'KeyL'] });
    await pick.click();
    await page.keyboard.press('AudioVolumeUp');
    assert.equal((await saved(page)).length, 1, 'une touche inconnue ne remplace rien');
    await page.locator('.k-seg div', { hasText: 'Pleins phares' }).click();
    assert.deepEqual((await saved(page)).at(-1), { command: 'hblight' });
    await page.close();
  });

  await t.test('YouTube : changer de chaîne repart d’un compte neuf, changer l’appui garde le repère', async () => {
    const { page } = await open(browser, find('youtube.videos'), 'fr', { channel: '@avant', seen: '2026' });
    assert.equal(await page.locator('#account').isVisible(), false, 'aucun compte demandé');
    await page.locator('.k-seg div', { hasText: 'dernière vidéo' }).click();
    assert.deepEqual((await saved(page)).at(-1), { channel: '@avant', seen: '2026', open: 'video' });
    await page.locator('#channel').fill('@apres');
    await page.locator('#channel').blur();
    assert.deepEqual((await saved(page)).at(-1), { channel: '@apres', open: 'video' });
    await page.close();
  });

  await t.test('annuler revient en arrière, puis tout remettre demande confirmation', async () => {
    const { page } = await open(browser, find('counter.counter'), 'fr', { step: 2, value: 10, reset: 5 });
    const [undo, reset] = [page.locator('.k-tool').nth(0), page.locator('.k-tool').nth(1)];
    assert.equal(await undo.isDisabled(), true);
    await page.fill('#value', '40');
    await page.dispatchEvent('#value', 'change');
    assert.equal((await saved(page)).at(-1).value, 40);
    await undo.click();
    assert.equal(await page.inputValue('#value'), '10');
    assert.equal((await saved(page)).at(-1).value, 10);
    const before = (await saved(page)).length;
    await reset.click();
    assert.equal((await saved(page)).length, before, 'un seul clic ne remet rien');
    await reset.click();
    assert.deepEqual((await saved(page)).at(-1), {});
    assert.equal(await page.inputValue('#value'), '0');
    await undo.click();
    assert.equal(await page.inputValue('#value'), '10');
    await page.close();
  });

  await t.test('Google Home : changer l’action avant l’arrivée de la liste garde la maison et la cible', async () => {
    const settings = { home: 'h', scope: 'room', target: 'r', targets: [], mode: 'on', brightness: 50 };
    const { page } = await open(browser, find('googlehome.control'), 'fr', settings);
    await page.selectOption('#mode', 'toggle');
    assert.deepEqual((await saved(page)).at(-1), { ...settings, mode: 'toggle' });
    await page.close();
  });

  await t.test('l’aperçu suit la touche, et un clic dessus l’essaie quand NovyDeck le permet', async () => {
    const entry = find('clock.timer');
    const page = await browser.newPage();
    await page.addInitScript(() => {
      window.sent = [];
      window.WebSocket = class extends EventTarget { static OPEN = 1; constructor() { super(); this.readyState = 1; window.sock = this; } send(raw) { window.sent.push(JSON.parse(raw)); } };
    });
    await page.goto(pathToFileURL(path.join(plugins, entry.folder, entry.page)).href);
    await page.evaluate(action => window.connectElgatoStreamDeckSocket(1, 'pi', 'r', JSON.stringify({ application: { language: 'fr' }, novydeck: { press: true, dark: false, colors: { accent: '#db2777' } } }), JSON.stringify({ context: 'key', action, payload: { settings: {} } })), entry.action);
    const image = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
    await page.evaluate(image => window.sock.dispatchEvent(new MessageEvent('message', { data: JSON.stringify({ event: 'novydeckPreview', payload: { image, title: '25:00' } }) })), image);
    assert.equal(await page.getAttribute('.k-key img', 'src'), image);
    assert.equal(await page.textContent('.k-key span'), '25:00');
    assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--accent')), '#db2777');
    await page.click('.k-key');
    assert.deepEqual(await page.evaluate(() => window.sent.at(-1)), { event: 'novydeckPress', context: 'key' });
    await page.close();
  });
});
