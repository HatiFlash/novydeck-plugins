// Habillage commun des fenêtres de réglages. Fichier d'origine : first-party/kit, copié par tools/sync_kit.py.
// Chaque page garde ses champs ordinaires et sa logique ; ce fichier dessine par-dessus : en-tête avec la touche,
// listes, compteurs, aides repliées, « Enregistré », annuler et réglages par défaut.
(() => {
  'use strict';
  const FR = { saved: 'Enregistré', undo: 'Annuler la dernière modification', reset: 'Réglages par défaut', sure: 'Tout remettre ?', search: 'Rechercher…', none: 'Aucun résultat', press: 'Essayer la touche', show: 'Afficher', help: 'Aide' };
  const EN = { saved: 'Saved', undo: 'Undo the last change', reset: 'Default settings', sure: 'Reset everything?', search: 'Search…', none: 'No result', press: 'Try the key', show: 'Show', help: 'Help' };
  const ICONS = {
    down: 'm6 9 6 6 6-6', check: 'm5 12.5 4.5 4.5L19 7.5', minus: 'M5 12h14', plus: 'M5 12h14M12 5v14', search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm5 12 4 4',
    undo: 'M9 14 4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3', reset: 'M4 12a8 8 0 1 0 2.6-5.9M4 4v4.5h4.5', eye: 'M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12ZM12 9.3a2.7 2.7 0 1 0 0 5.4 2.7 2.7 0 0 0 0-5.4Z',
    toggle: 'M8 6h8a6 6 0 0 1 0 12H8A6 6 0 0 1 8 6Zm8 3.200a2.800 2.800 0 1 0 0 5.600 2.800 2.800 0 0 0 0-5.600Z', on: 'M12 3v8M6.8 6.5a8 8 0 1 0 10.4 0', off: 'M12 3v8M6.8 6.5a8 8 0 1 0 10.4 0M4 3l16 18',
    up: 'M12 19V5m-6 6 6-6 6 6', lower: 'M12 5v14m-6-6 6 6 6-6', set: 'M4 8h9m5 0h2M4 16h2m5 0h9M15.5 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Zm-7 8a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z',
    auto: 'M12 3.5 13.8 9l5.7 1.8-5.7 1.9L12 18.3l-1.8-5.6-5.7-1.9L10.2 9ZM19 16v4m-2-2h4', next: 'M5 5v14l10-7ZM19 5v14', mic: 'M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Zm-6 8a6 6 0 0 0 12 0M12 17v4', voice: 'M5 10v4h3l5 4V6l-5 4Zm11-1a4 4 0 0 1 0 6m2.5-8.500a8 8 0 0 1 0 11',
    text: 'M9 4 7 20M17 4l-2 16M4 9h16M3.500 15h16', list: 'M9 6h11M9 12h11M9 18h11M4.500 6h.010M4.500 12h.010M4.500 18h.010', screen: 'M4 5h16v11H4ZM9 20h6m-3-4v4', night: 'M20 14.500A8.500 8.500 0 0 1 9.500 4 8.500 8.500 0 1 0 20 14.500Z', clock: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16Zm0 4v4.500l3 1.800', black: 'M4 5h16v14H4ZM4 19 20 5',
    lens: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16Zm0 5a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z', near: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm5 12 4 4M11 8v6m-3-3h6', wide: 'M4 9V5h4m8 0h4v4m0 6v4h-4m-8 0H4v-4', device: 'M12 3a6 6 0 0 0-3.500 10.900V16h7v-2.100A6 6 0 0 0 12 3ZM9.500 20h5', room: 'M4 11 12 4l8 7v9H4ZM10 20v-6h4v6', group: 'M4 4h7v7H4Zm9 0h7v7h-7ZM4 13h7v7H4Zm9 0h7v7h-7Z',
  };
  const svg = name => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('class', 'k-ico'); s.setAttribute('aria-hidden', 'true'); const p = document.createElementNS('http://www.w3.org/2000/svg', 'path'); p.setAttribute('d', ICONS[name] || ''); s.append(p); return s; };
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; if (tag === 'button') e.type = 'button'; e.append(...kids); return e; };
  const put = (node, key, value) => { if (node[key] !== value) node[key] = value; };
  const tell = (input, ...types) => types.forEach(type => input.dispatchEvent(new Event(type, { bubbles: true })));
  let words = EN, socket, context = '', action = '', current = {}, history = [], head, usual, saved, undo, replaying = false, open = null;

  // Une page change souvent ses champs par programme : on redessine après coup, une seule fois par image.
  const jobs = []; let queued = false;
  const later = () => { if (!queued) { queued = true; queueMicrotask(() => { queued = false; for (const job of jobs) job(); }); } };
  for (const [proto, keys] of [[HTMLSelectElement.prototype, ['value', 'selectedIndex']], [HTMLInputElement.prototype, ['value', 'checked', 'min', 'max', 'step']]])
    for (const key of keys) { const d = Object.getOwnPropertyDescriptor(proto, key); if (d?.set) Object.defineProperty(proto, key, { ...d, set(v) { d.set.call(this, v); later(); } }); }

  // La connexion au plugin : on suit ce qui est enregistré, et l'image de la touche si l'application l'envoie.
  const Native = window.WebSocket;
  function settingsSent(next) {
    if (JSON.stringify(next) === JSON.stringify(current)) return;
    if (!replaying) { history.push(current); if (history.length > 30) history.shift(); }
    current = structuredClone(next); flash();
  }
  if (Native) window.WebSocket = class extends Native {
    constructor(...args) { super(...args); socket = this; this.addEventListener?.('message', e => { let m; try { m = JSON.parse(e.data); } catch (_) { return; } heard(m); }); }
    send(raw) { super.send(raw); let m; try { m = JSON.parse(raw); } catch (_) { return; } if (m.event === 'setSettings') settingsSent(m.payload || {}); }
  };
  function heard(m) {
    if (m.event === 'didReceiveSettings' && m.context === context) { current = structuredClone(m.payload?.settings || {}); refreshTools(); }
    if (m.event === 'novydeckPreview') preview(m.payload || {});
  }
  // « Enregistré » s'affiche en haut : le message du bas reste pour le reste.
  jobs.push(() => { for (const id of ['notice', 'message']) { const n = document.getElementById(id), same = n?.textContent === words.saved; if (n && n.classList.contains('k-same') !== same) n.classList.toggle('k-same', same); } });
  function flash() { if (!saved) return; refreshTools(); saved.lastChild.data = words.saved; saved.classList.add('k-on'); clearTimeout(flash.t); flash.t = setTimeout(() => saved.classList.remove('k-on'), 1800); }
  function refreshTools() { if (undo) undo.disabled = !history.length; }
  // Rejoue des réglages comme si l'application venait de les envoyer : la page se remplit toute seule.
  function apply(settings) {
    if (!socket) return; replaying = true;
    socket.send(JSON.stringify({ event: 'setSettings', context, payload: settings }));
    socket.onmessage?.({ data: JSON.stringify({ event: 'didReceiveSettings', context, payload: { settings } }) });
    replaying = false; refreshTools();
  }

  function preview({ image, title }) {
    if (!head) return; const key = head.querySelector('.k-key');
    const picture = key.querySelector('img');
    if (typeof image === 'string' && image.startsWith('data:image/')) put(picture, 'src', image); else if (image === null && usual) put(picture, 'src', usual);
    let t = key.querySelector('span'); if (typeof title === 'string') { if (!t) key.append(t = el('span')); put(t, 'textContent', title); }
  }
  function header(info) {
    const h1 = document.querySelector('body>h1'); if (!h1 || head) return;
    const kind = action.split('.').pop() || 'plugin', other = new Map((document.body.dataset.pictures || '').split(',').map(pair => pair.split('=')));
    const base = 'images/' + (other.get(kind) || kind), tries = [base + '@2x.png', base + '.png', 'images/plugin@2x.png'];
    const pic = () => { const i = el('img'); let n = 0; i.alt = ''; i.draggable = false; i.onerror = () => { if (++n < tries.length) usual = i.src = tries[n]; }; usual = i.src = tries[0]; return i; };
    const press = info.novydeck?.press === true, key = el(press ? 'button' : 'div', 'k-key', pic());
    if (press) { key.title = words.press; key.setAttribute('aria-label', words.press); key.onclick = () => { socket?.send(JSON.stringify({ event: 'novydeckPress', context })); key.classList.add('k-pressed'); setTimeout(() => key.classList.remove('k-pressed'), 130); }; }
    const text = el('div', 'k-text', h1), status = document.querySelector('body>.state'), [english, french] = (document.body.dataset.name || '').split('|'), sub = words === FR && french ? french : english;
    if (sub && sub !== h1.textContent) text.append(el('p', 'k-sub', sub));
    if (status) text.append(status);
    saved = el('div', 'k-saved', svg('check'), words.saved); saved.setAttribute('role', 'status');
    undo = el('button', 'k-tool', svg('undo')); undo.title = words.undo; undo.setAttribute('aria-label', words.undo); undo.disabled = true;
    undo.onclick = () => { const back = history.pop(); if (back) apply(back); };
    const reset = el('button', 'k-tool', svg('reset')); reset.title = words.reset; reset.setAttribute('aria-label', words.reset); let armed;
    const calm = () => { clearTimeout(armed); armed = 0; reset.classList.remove('k-armed'); reset.replaceChildren(svg('reset')); };
    reset.onclick = () => { if (!armed) { reset.classList.add('k-armed'); reset.append(words.sure); armed = setTimeout(calm, 3500); return; } calm(); history.push(current); apply({}); };
    const tools = el('div', 'k-tools', saved, undo, reset);
    const glow = el('div', 'k-glow', pic()); head = el('header', 'k-head', glow, key, text, tools);
    document.body.prepend(head);
    document.addEventListener('keydown', e => { if ((e.ctrlKey || e.metaKey) && e.key === 'z' && !/^(textarea|input)$/i.test(e.target.tagName)) undo.click(); });
  }

  // Listes : peu de choix courts → côte à côte ; sinon une liste, avec recherche quand elle est longue.
  const shown = s => [...s.options].filter(o => !o.hidden && !(o.value === '' && o.dataset.i18n));
  function picker(select) {
    const box = el('div', 'k-pick'); select.replaceWith(box); box.append(select); let drawn = '', face;
    const choose = value => { if (select.disabled) return; if (select.value !== value) { select.value = value; tell(select, 'input', 'change'); } select.focus({ preventScroll: true }); };
    const draw = () => {
      const all = shown(select), grouped = !!select.querySelector('optgroup'), width = all.reduce((n, o) => n + o.textContent.length + 2, 0);
      const tall = select.dataset.view === 'tall', side = select.dataset.view !== 'list' && !grouped && all.length > 1 && (tall || (all.length < 5 && width < 52 && all.every(o => o.textContent.length < (all.length < 4 ? 22 : 19))));
      const at = select.selectedOptions[0], key = JSON.stringify([side, all.map(o => [o.value, o.textContent, o.disabled]), at?.value, at?.textContent, select.disabled]);
      if (key === drawn) return; drawn = key; box.classList.toggle('k-off', select.disabled);
      if (side) {
        const next = el('div', 'k-seg' + (tall ? ' k-tall' : '')); next.setAttribute('aria-hidden', 'true');
        for (const o of all) { const d = el('div', o === at ? 'k-on' : ''); if (o.dataset.icon) d.append(svg(o.dataset.icon)); d.append(o.textContent); d.onclick = () => choose(o.value); next.append(d); }
        face?.remove(); face = next;
      } else {
        const next = el('div', 'k-btn' + (at && at.value !== '' ? '' : ' k-none')); next.setAttribute('aria-hidden', 'true');
        if (at?.dataset.icon) next.append(svg(at.dataset.icon)); const b = el('b', '', at?.textContent || '—'); next.append(b, svg('down')); next.onclick = () => { if (!select.disabled) list(select, box, choose); };
        face?.remove(); face = next;
      }
      box.append(face); if (open?.select === select) open.fill();
    };
    select.addEventListener('keydown', e => { if (face?.classList.contains('k-btn') && !select.disabled && (['Enter', ' ', 'F4'].includes(e.key) || (e.altKey && e.key.startsWith('Arrow')))) { e.preventDefault(); list(select, box, choose); } });
    select.addEventListener('mousedown', e => e.preventDefault());
    jobs.push(draw); draw();
  }
  const plain = s => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  function list(select, box, choose) {
    if (open) { const same = open.select === select; open.close(); if (same) return; }
    const items = el('div'), panel = el('div', 'k-list'), many = select.options.length > 8, search = el('input'); let at = -1, rows = [];
    if (many) { search.type = 'search'; search.placeholder = words.search; search.setAttribute('aria-label', words.search); panel.append(search); } panel.append(items); panel.setAttribute('aria-hidden', many ? 'false' : 'true');
    const mark = (n, scroll) => { rows[at]?.classList.remove('k-at'); at = n; rows[at]?.classList.add('k-at'); if (scroll) rows[at]?.scrollIntoView({ block: 'nearest' }); };
    const fill = () => {
      const q = plain(search.value.trim()); items.replaceChildren(); rows = []; let group = null;
      for (const o of select.options) {
        if (o.hidden || (q && !plain(o.textContent + ' ' + o.value).includes(q))) continue; const g = o.parentElement.tagName === 'OPTGROUP' ? o.parentElement.label : null;
        if (g !== group) { group = g; if (g) items.append(el('div', 'k-group', g)); }
        const row = el('div', 'k-item' + (o.selected ? ' k-on' : '') + (o.disabled ? ' k-no' : '')); if (o.dataset.icon) row.append(svg(o.dataset.icon)); row.append(el('b', '', o.textContent)); if (o.selected) row.append(svg('check'));
        const n = rows.length; row.onmousemove = () => { if (at !== n) mark(n); }; row.onclick = () => { close(); choose(o.value); }; items.append(row); rows.push(row);
      }
      if (!rows.length) items.append(el('div', 'k-group', words.none)); place(); mark(Math.max(0, rows.findIndex(r => r.classList.contains('k-on'))), true);
    };
    const place = () => {
      const r = box.getBoundingClientRect(), under = innerHeight - r.bottom - 14, over = r.top - 14, up = under < 190 && over > under, room = Math.min(340, up ? over : under);
      Object.assign(panel.style, { left: r.left + 'px', width: r.width + 'px', maxHeight: Math.max(120, room) + 'px', top: up ? '' : r.bottom + 6 + 'px', bottom: up ? innerHeight - r.top + 6 + 'px' : '' });
    };
    const away = e => { if (!panel.contains(e.target) && !box.contains(e.target)) close(); };
    const keys = e => {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); select.focus({ preventScroll: true }); }
      else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); mark(Math.min(rows.length - 1, Math.max(0, at + (e.key === 'ArrowDown' ? 1 : -1))), true); }
      else if (e.key === 'Enter' || (e.key === ' ' && !many)) { e.preventDefault(); rows[at]?.click(); } else if (e.key === 'Tab') close(); else return; e.stopPropagation();
    };
    const close = () => { panel.remove(); box.classList.remove('k-open'); removeEventListener('pointerdown', away, true); removeEventListener('keydown', keys, true); removeEventListener('scroll', slide, true); removeEventListener('resize', close); open = null; };
    const slide = e => { if (!panel.contains(e.target)) place(); };
    document.body.append(panel); box.classList.add('k-open'); search.oninput = fill; open = { select, close, fill };
    addEventListener('pointerdown', away, true); addEventListener('keydown', keys, true); addEventListener('scroll', slide, true); addEventListener('resize', close); fill(); if (many) search.focus({ preventScroll: true });
  }

  function chips(input, host) {
    const raw = input.dataset.presets; if (!raw) return; const row = el('div', 'k-chips');
    for (const part of raw.split(',')) { const [value, label] = part.split('='), c = el('button', 'k-chip', label || value + (input.dataset.unit ? ' ' + input.dataset.unit : '')); c.dataset.value = value; c.onclick = () => { input.value = value; tell(input, 'input', 'change'); }; row.append(c); }
    host.after(row); jobs.push(() => row.querySelectorAll('.k-chip').forEach(c => c.classList.toggle('k-on', c.dataset.value === input.value)));
    jobs.push(() => put(row, 'hidden', input.disabled));
  }
  function stepper(input) {
    const box = el('div', 'k-step'); input.replaceWith(box); const side = (name, dir) => {
      const b = el('button', '', svg(name)); b.tabIndex = -1; b.setAttribute('aria-hidden', 'true'); let wait, moved;
      const once = () => { const before = input.value; try { dir > 0 ? input.stepUp() : input.stepDown(); } catch (_) { return; } if (input.value !== before) { moved = true; tell(input, 'input'); } };
      const stop = () => { clearTimeout(wait); if (moved) { moved = false; tell(input, 'change'); } };
      b.onpointerdown = e => { if (e.button || input.disabled) return; e.preventDefault(); b.setPointerCapture?.(e.pointerId); once(); const again = () => { once(); wait = setTimeout(again, 70); }; wait = setTimeout(again, 420); };
      b.onpointerup = b.onpointercancel = b.onlostpointercapture = stop; return b;
    };
    box.append(side('minus', -1), input); if (input.dataset.unit) box.append(el('em', '', input.dataset.unit)); box.append(side('plus', 1)); chips(input, box);
  }
  function slider(input) { jobs.push(() => { const min = +input.min || 0, max = +(input.max || 100), p = ((input.value - min) / (max - min || 1)) * 100; input.style.setProperty('--p', `calc(${p}% + ${(10 - p / 5).toFixed(1)}px)`); }); input.addEventListener('input', later); chips(input, input); }
  function helper(small) {
    const field = small.closest('.field') || small.parentElement, label = field.querySelector(':scope>label,:scope>.k-label'); if (!label || field.querySelector('.k-info')) return;
    const b = el('button', 'k-info', 'i'); b.title = words.help; b.setAttribute('aria-label', words.help); b.setAttribute('aria-expanded', 'false'); small.classList.add('k-help'); small.hidden = true;
    b.onclick = e => { e.preventDefault(); e.stopPropagation(); small.hidden = !small.hidden; b.setAttribute('aria-expanded', String(!small.hidden)); };
    const box = label.querySelector(':scope>input'); box ? label.insertBefore(b, box.nextSibling?.nextSibling || null) : label.append(b);
  }
  function wrap(input, icon) { const box = el('div', 'k-field' + (icon ? ' k-lead' : '')); input.replaceWith(box); if (icon) box.append(svg(icon)); box.append(input); return box; }
  function dress(root) {
    for (const s of root.querySelectorAll('select')) if (!s.closest('.k-pick')) picker(s);
    for (const i of root.querySelectorAll('input')) {
      if (i.closest('.k-step,.k-list,.k-field') || i.dataset.dressed) continue;
      if (i.type === 'number' && i.step !== 'any') { i.dataset.dressed = 1; stepper(i); } else if (i.type === 'range') { i.dataset.dressed = 1; slider(i); } else if (i.type === 'search' || i.dataset.icon) wrap(i, i.dataset.icon || 'search');
      else if (i.type === 'password') { const box = wrap(i), eye = el('button', 'k-tool', svg('eye')); eye.title = words.show; eye.setAttribute('aria-label', words.show); eye.onclick = () => { i.type = i.type === 'password' ? 'text' : 'password'; }; box.classList.add('k-trail'); box.append(eye); }
    }
    for (const s of root.querySelectorAll('small[data-help]')) if (!s.classList.contains('k-help')) helper(s);
  }

  function paint(info) {
    const c = info.novydeck?.colors; if (!c) return; const set = (name, value) => { if (/^#[0-9a-f]{6}$/i.test(value || '')) document.documentElement.style.setProperty(name, value); };
    for (const [name, key] of [['--bg', 'bg'], ['--card', 'card'], ['--sunken', 'sunken'], ['--over', 'over'], ['--line', 'line'], ['--border', 'border'], ['--ink', 'ink'], ['--soft', 'soft'], ['--muted', 'muted'], ['--accent', 'accent'], ['--on-accent', 'onAccent'], ['--good', 'good'], ['--warn', 'warn'], ['--bad', 'bad']]) set(name, c[key]);
    if (info.novydeck.dark === false) document.documentElement.style.colorScheme = 'light';
  }
  function start(infoText, actionText) {
    let info = {}; try { info = JSON.parse(infoText) || {}; } catch (_) {} try { const a = JSON.parse(actionText); context = a.context || ''; action = a.action || ''; current = structuredClone(a.payload?.settings || {}); } catch (_) {}
    words = String(info.application?.language || '').startsWith('fr') ? FR : EN; paint(info); return info;
  }
  function ready() {
    // L'application ajoute son propre style aux pages ordinaires : celles-ci ont déjà le leur.
    document.getElementById('novydeck-pi-theme')?.remove();
    if (document.body.dataset.tint) document.documentElement.style.setProperty('--tint', document.body.dataset.tint);
    const page = window.connectElgatoStreamDeckSocket; if (typeof page !== 'function') return;
    window.connectElgatoStreamDeckSocket = (port, uuid, register, infoText, actionText) => {
      const info = start(infoText, actionText); page(port, uuid, register, infoText, actionText); dress(document); header(info); later();
      new MutationObserver(() => { dress(document); later(); }).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['disabled', 'hidden', 'min', 'max', 'label'] });
      const size = () => window.ipc?.postMessage?.('novydeck:height:' + Math.ceil(document.body.getBoundingClientRect().height)); size(); new ResizeObserver(size).observe(document.body);
    };
  }
  document.readyState === 'loading' ? document.addEventListener('DOMContentLoaded', ready) : ready();
})();
