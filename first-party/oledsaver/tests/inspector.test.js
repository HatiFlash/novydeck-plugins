'use strict';
// node --test first-party/oledsaver/tests/inspector.test.js
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const inspectorPath = path.join(__dirname, '../../plugins/com.novydeck.oledsaver.sdPlugin/inspector.html');
const scriptSource = (() => {
  const html = fs.readFileSync(inspectorPath, 'utf8');
  const match = html.match(/<script>([\s\S]*?)<\/script>/);
  assert.ok(match, 'script block found in inspector.html');
  return match[1];
})();

function createHarness() {
  const makeEl = (tag, attrs = {}) => {
    const el = {
      tagName: tag.toUpperCase(),
      type: attrs.type || '',
      name: attrs.name || '',
      value: attrs.value || '',
      checked: Boolean(attrs.checked),
      disabled: false,
      className: '',
      textContent: '',
      dataset: attrs.dataset || {},
      children: [],
      listeners: {},
      append(...nodes) {
        for (const n of nodes) if (typeof n === 'object' && n) this.children.push(n);
      },
      replaceChildren(...nodes) {
        this.children = [];
        this.append(...nodes);
      },
      addEventListener(ev, fn) {
        (this.listeners[ev] ||= []).push(fn);
      },
      dispatch(ev) {
        for (const fn of this.listeners[ev] || []) fn({ target: this });
      },
      querySelectorAll(sel) {
        const out = [];
        const walk = (node) => {
          for (const c of node.children) {
            if (sel === 'input' && c.tagName === 'INPUT') out.push(c);
            else if (sel === 'input:checked' && c.tagName === 'INPUT' && c.checked) out.push(c);
            walk(c);
          }
        };
        walk(this);
        return out;
      },
    };
    return el;
  };

  const ids = {
    screens: makeEl('div'),
    mode: makeEl('select', { value: 'toggle' }),
    look: makeEl('select', { value: 'black' }),
    closeOnMove: makeEl('input', { type: 'checkbox' }),
    keepFocus: makeEl('input', { type: 'checkbox' }),
    notice: makeEl('div'),
  };
  const radios = ['others', 'primary', 'all', 'choose'].map((value) => makeEl('input', { type: 'radio', name: 'scope', value }));
  const sent = [];
  let wsInstance = null;

  class FakeWebSocket {
    static OPEN = 1;
    constructor() {
      this.readyState = FakeWebSocket.OPEN;
      wsInstance = this;
    }
    send(msg) {
      sent.push(JSON.parse(msg));
    }
  }

  const document = {
    documentElement: { lang: 'en' },
    getElementById: (id) => ids[id],
    createElement: (tag) => makeEl(tag),
    querySelector(sel) {
      if (sel === 'input[name=scope]:checked') return radios.find((r) => r.checked) || null;
      const m = sel.match(/^input\[name=scope\]\[value=(\w+)\]$/);
      if (m) return radios.find((r) => r.value === m[1]) || null;
      return null;
    },
    querySelectorAll(sel) {
      if (sel === 'input[name=scope]') return radios;
      return [];
    },
  };

  const sandbox = {
    document,
    WebSocket: FakeWebSocket,
    console,
    setTimeout: () => 1,
    clearTimeout: () => {},
  };
  vm.createContext(sandbox);
  vm.runInContext(scriptSource, sandbox);

  function openWith(initialSettings, monitors) {
    sent.length = 0;
    sandbox.connectElgatoStreamDeckSocket(
      1234,
      'uuid',
      'registerPropertyInspector',
      JSON.stringify({ application: { language: 'en' } }),
      JSON.stringify({ context: 'ctx1', payload: { settings: initialSettings } })
    );
    wsInstance.onmessage({
      data: JSON.stringify({ event: 'sendToPropertyInspector', context: 'ctx1', payload: { monitors } }),
    });
  }

  function checkboxes() {
    return ids.screens.querySelectorAll('input');
  }

  return { sandbox, ids, radios, sent, openWith, checkboxes };
}

test('exact rectangle takes precedence over name: only the screen at the saved position is preselected, no rewrite on open', () => {
  const h = createHarness();
  const saved = {
    mode: 'on',
    monitors: [{ name: '\\\\.\DISPLAY2', index: 1, x: 1920, y: 0, w: 1920, h: 1080 }],
    monitor: 1,
  };
  const monitors = [
    { index: 0, name: '\\\\.\DISPLAY2', x: 0, y: 0, width: 2560, height: 1440, primary: true },
    { index: 1, name: '\\\\.\DISPLAY1', x: 1920, y: 0, width: 1920, height: 1080, primary: false },
  ];
  h.openWith(saved, monitors);

  const boxes = h.checkboxes();
  assert.equal(boxes.length, 2);
  assert.deepEqual(boxes.map((b) => b.checked), [false, true]);
  assert.equal(h.sent.filter((m) => m.event === 'setSettings').length, 0);
});

test('renumbering: saved DISPLAY1 at 0,0 2560x1440 now belongs to primary DISPLAY3 at the same position', () => {
  const h = createHarness();
  const saved = {
    monitors: [{ name: '\\\\.\DISPLAY1', index: 0, x: 0, y: 0, w: 2560, h: 1440 }],
    monitor: 0,
  };
  const monitors = [
    { index: 0, name: '\\\\.\DISPLAY3', x: 0, y: 0, width: 2560, height: 1440, primary: true },
    { index: 1, name: '\\\\.\DISPLAY1', x: 2560, y: 0, width: 1920, height: 1080, primary: false },
  ];
  h.openWith(saved, monitors);

  assert.deepEqual(h.checkboxes().map((b) => b.checked), [true, false]);
  assert.equal(h.sent.filter((m) => m.event === 'setSettings').length, 0);
});

test('falls back to rectangle when name is missing, then to index when both are missing', () => {
  const h = createHarness();
  const monitors = [
    { index: 0, name: '\\.\DISPLAY1', x: 0, y: 0, width: 1920, height: 1080, primary: true },
    { index: 1, name: '\\.\DISPLAY2', x: 1920, y: 0, width: 2560, height: 1440, primary: false },
  ];

  h.openWith({ monitors: [{ name: '\\.\DISPLAY9', index: 0, x: 1920, y: 0, w: 2560, h: 1440 }] }, monitors);
  assert.deepEqual(h.checkboxes().map((b) => b.checked), [false, true]);

  h.openWith({ monitors: [{ name: '\\.\DISPLAY9', index: 1, x: 9999, y: 0, w: 800, h: 600 }] }, monitors);
  assert.deepEqual(h.checkboxes().map((b) => b.checked), [false, true]);
});

test('re-selecting a screen saves current name and geometry', () => {
  const h = createHarness();
  const monitors = [
    { index: 0, name: '\\.\DISPLAY2', x: 0, y: 0, width: 2560, height: 1440, primary: true },
    { index: 1, name: '\\.\DISPLAY1', x: 2560, y: 0, width: 1920, height: 1080, primary: false },
  ];
  h.openWith({ monitors: [{ name: '\\.\DISPLAY2', index: 1, x: 1920, y: 0, w: 1920, h: 1080 }] }, monitors);

  const boxes = h.checkboxes();
  boxes[0].checked = false;
  boxes[1].checked = true;
  boxes[1].dispatch('change');

  const setMsgs = h.sent.filter((m) => m.event === 'setSettings');
  assert.equal(setMsgs.length, 1);
  assert.deepEqual(setMsgs[0].payload.monitors, [
    { name: '\\.\DISPLAY1', index: 1, x: 2560, y: 0, w: 1920, h: 1080 },
  ]);
  assert.equal(setMsgs[0].payload.monitor, 1);
});

test('legacy single-monitor setting preselects by index without rewriting on open', () => {
  const h = createHarness();
  const monitors = [
    { index: 0, name: '\\.\DISPLAY1', x: 0, y: 0, width: 1920, height: 1080, primary: true },
    { index: 1, name: '\\.\DISPLAY2', x: 1920, y: 0, width: 1920, height: 1080, primary: false },
  ];
  h.openWith({ monitor: 1 }, monitors);
  assert.deepEqual(h.checkboxes().map((b) => b.checked), [false, true]);
  assert.equal(h.sent.filter((m) => m.event === 'setSettings').length, 0);
});
