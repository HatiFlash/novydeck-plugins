/* Home Assistant : actions prédéfinies pour « Appeler un service » / predefined actions.
   Table pure (sans DOM) chargée par inspector.html et testée par node :
   first-party/homeassistant/tests/presets.test.js.
   Un préréglage se traduit toujours en {domain, service, data} : les mêmes clés de réglages
   qu'avant 1.2.0, donc le backend Rust et les touches existantes restent compatibles. */
(function (root) {
  'use strict';
  const L = (en, fr) => ({ en, fr });
  const pct = (key, en, fr, def) => ({ key, type: 'number', min: 1, max: 100, step: 1, int: true, unit: '%', label: L(en, fr), def });
  const onOffToggle = (extra) => [
    { id: 'on', service: 'turn_on', label: L('Turn on', 'Allumer') },
    { id: 'off', service: 'turn_off', label: L('Turn off', 'Éteindre') },
    { id: 'toggle', service: 'toggle', label: L('Toggle', 'Basculer') },
  ].concat(extra || []);
  const activate = (id, svc) => [{ id, service: svc, label: L('Activate', 'Activer') }];

  // svc absent = le domaine de l'entité ; param : paramètre unique (number | choice) rangé dans data[param.key].
  const TABLE = {
    light: onOffToggle([
      { id: 'brightness', service: 'turn_on', label: L('Turn on at brightness (%)', 'Allumer à une luminosité (%)'), param: pct('brightness_pct', 'Brightness (%)', 'Luminosité (%)', 50) },
      { id: 'color_temp', service: 'turn_on', label: L('Turn on at colour temperature (K)', 'Allumer à une température de couleur (K)'), param: { key: 'color_temp_kelvin', type: 'number', min: 1500, max: 10000, step: 100, int: true, unit: 'K', label: L('Colour temperature (K)', 'Température de couleur (K)'), def: 2700 } },
    ]),
    switch: onOffToggle(),
    input_boolean: onOffToggle(),
    fan: onOffToggle(),
    siren: onOffToggle(),
    automation: [
      { id: 'on', service: 'turn_on', label: L('Enable', 'Activer') },
      { id: 'off', service: 'turn_off', label: L('Disable', 'Désactiver') },
      { id: 'toggle', service: 'toggle', label: L('Toggle', 'Basculer') },
      { id: 'trigger', service: 'trigger', label: L('Trigger now', 'Déclencher') },
    ],
    cover: [
      { id: 'open', service: 'open_cover', label: L('Open', 'Ouvrir') },
      { id: 'close', service: 'close_cover', label: L('Close', 'Fermer') },
      { id: 'stop', service: 'stop_cover', label: L('Stop', 'Arrêter') },
      { id: 'position', service: 'set_cover_position', label: L('Position (%)', 'Position (%)'), param: { key: 'position', type: 'number', min: 0, max: 100, step: 1, int: true, unit: '%', label: L('Position (%)', 'Position (%)'), def: 50 } },
    ],
    media_player: [
      { id: 'playpause', service: 'media_play_pause', label: L('Play / Pause', 'Lecture / Pause') },
      { id: 'play', service: 'media_play', label: L('Play', 'Lecture') },
      { id: 'pause', service: 'media_pause', label: L('Pause', 'Pause') },
      { id: 'next', service: 'media_next_track', label: L('Next', 'Suivant') },
      { id: 'previous', service: 'media_previous_track', label: L('Previous', 'Précédent') },
      { id: 'volume', service: 'volume_set', label: L('Volume (%)', 'Volume (%)'), param: { key: 'volume_level', type: 'number', min: 0, max: 100, step: 1, int: true, unit: '%', scale: 0.01, label: L('Volume (%)', 'Volume (%)'), def: 30 } },
      { id: 'mute', service: 'volume_mute', fixed: { is_volume_muted: true }, label: L('Mute', 'Couper le son') },
      { id: 'unmute', service: 'volume_mute', fixed: { is_volume_muted: false }, label: L('Unmute', 'Rétablir le son') },
    ],
    scene: activate('activate', 'turn_on'),
    script: [{ id: 'run', service: 'turn_on', label: L('Run', 'Exécuter') }],
    button: [{ id: 'press', service: 'press', label: L('Press', 'Appuyer') }],
    input_button: [{ id: 'press', service: 'press', label: L('Press', 'Appuyer') }],
    lock: [
      { id: 'lock', service: 'lock', label: L('Lock', 'Verrouiller') },
      { id: 'unlock', service: 'unlock', label: L('Unlock', 'Déverrouiller') },
    ],
    climate: [
      { id: 'temperature', service: 'set_temperature', label: L('Target temperature (°C)', 'Température cible (°C)'), param: { key: 'temperature', type: 'number', min: 5, max: 35, step: 0.5, unit: '°C', label: L('Temperature (°C)', 'Température (°C)'), def: 20 } },
      { id: 'hvac_mode', service: 'set_hvac_mode', label: L('Mode', 'Mode'), param: { key: 'hvac_mode', type: 'choice', optionsFrom: 'hvac_modes', fallback: ['off', 'heat', 'cool', 'heat_cool', 'auto', 'dry', 'fan_only'], label: L('Mode', 'Mode') } },
    ],
    vacuum: [
      { id: 'start', service: 'start', label: L('Start', 'Démarrer') },
      { id: 'pause', service: 'pause', label: L('Pause', 'Pause') },
      { id: 'return', service: 'return_to_base', label: L('Return to base', 'Retour à la base') },
    ],
    input_number: [{ id: 'set', service: 'set_value', label: L('Set value', 'Définir la valeur'), param: { key: 'value', type: 'number', free: true, boundsFrom: true, step: 1, label: L('Value', 'Valeur'), def: 0 } }],
    number: [{ id: 'set', service: 'set_value', label: L('Set value', 'Définir la valeur'), param: { key: 'value', type: 'number', free: true, boundsFrom: true, step: 1, label: L('Value', 'Valeur'), def: 0 } }],
    input_select: [{ id: 'option', service: 'select_option', label: L('Choose an option', 'Choisir une option'), param: { key: 'option', type: 'choice', optionsFrom: 'options', label: L('Option', 'Option') } }],
    select: [{ id: 'option', service: 'select_option', label: L('Choose an option', 'Choisir une option'), param: { key: 'option', type: 'choice', optionsFrom: 'options', label: L('Option', 'Option') } }],
  };
  // Cible = groupe d'entités (domaines éventuellement mélangés) : services génériques
  // homeassistant.* ; « Basculer » est décidé par le plugin d'après l'état du groupe
  // (au moins une allumée → tout éteindre, sinon tout allumer).
  const GROUP = '__group';
  TABLE[GROUP] = [
    { id: 'on', domain: 'homeassistant', service: 'turn_on', label: L('Turn all on', 'Tout allumer') },
    { id: 'off', domain: 'homeassistant', service: 'turn_off', label: L('Turn all off', 'Tout éteindre') },
    { id: 'toggle', domain: 'homeassistant', service: 'toggle', label: L('Toggle (any on → all off, else all on)', 'Basculer (au moins une allumée → tout éteindre, sinon tout allumer)') },
  ];
  for (const dom of Object.keys(TABLE)) for (const p of TABLE[dom]) { p.domain = p.domain || dom; p.svc = p.svc || null; }

  const CUSTOM = '__custom';
  const domainOf = (entityId) => { const m = /^([a-z0-9_]+)\./.exec(String(entityId || '').trim()); return m ? m[1] : ''; };
  const forDomain = (dom) => TABLE[dom] || [];
  const byId = (dom, id) => forDomain(dom).find((p) => p.id === id) || null;
  const first = (dom) => forDomain(dom)[0] || null;
  const serviceDomain = (p) => p.svc || p.domain;
  const isEmpty = (domain, service, data) => !String(domain || '').trim() && !String(service || '').trim() && !String(data || '').trim();
  const label = (p, lang) => p.label[lang] || p.label.en;

  /** Valide la valeur d'un paramètre numérique/choix ; renvoie la valeur normalisée ou null. */
  function validate(p, value, bounds) {
    if (!p.param) return null;
    const q = p.param;
    if (q.type === 'choice') {
      const s = String(value === undefined || value === null ? '' : value).trim();
      return s && s.length <= 128 ? s : null;
    }
    if (value === '' || value === null || value === undefined) return null;
    const n = Number(value);
    if (!Number.isFinite(n)) return null;
    if (q.int && !Number.isInteger(n)) return null;
    const lo = q.boundsFrom && bounds && Number.isFinite(bounds.min) ? bounds.min : q.min;
    const hi = q.boundsFrom && bounds && Number.isFinite(bounds.max) ? bounds.max : q.max;
    if (lo !== undefined && n < lo) return null;
    if (hi !== undefined && n > hi) return null;
    return n;
  }

  /** Préréglage + valeur → {domain, service, data} (data = texte JSON, '' sans donnée) ; null si valeur invalide. */
  function build(p, value, bounds) {
    const out = { domain: serviceDomain(p), service: p.service, data: '' };
    const obj = Object.assign({}, p.fixed || {});
    if (p.param) {
      const v = validate(p, value, bounds);
      if (v === null) return null;
      obj[p.param.key] = p.param.type === 'choice' ? v : p.param.scale ? Math.round(v * p.param.scale * 1e6) / 1e6 : v;
    }
    if (Object.keys(obj).length) out.data = JSON.stringify(obj);
    return out;
  }

  /** Inverse : (domaine de l'entité, domain/service/data enregistrés) → {preset, value} ou null (= Personnalisé). */
  function match(entityDomain, domain, service, data) {
    const dom = String(entityDomain || '');
    const text = String(data === undefined || data === null ? '' : data).trim();
    let obj;
    if (!text) obj = {};
    else {
      try { obj = JSON.parse(text); } catch (_) { return null; }
      if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return null;
    }
    for (const p of forDomain(dom)) {
      if (serviceDomain(p) !== String(domain || '').trim() || p.service !== String(service || '').trim()) continue;
      const rest = Object.assign({}, obj);
      let ok = true;
      for (const k of Object.keys(p.fixed || {})) { if (rest[k] !== p.fixed[k]) ok = false; delete rest[k]; }
      if (!ok) continue;
      if (!p.param) { if (Object.keys(rest).length === 0) return { preset: p, value: null }; continue; }
      const keys = Object.keys(rest);
      if (keys.length !== 1 || keys[0] !== p.param.key) continue;
      let v = rest[p.param.key];
      if (p.param.type === 'choice') { if (typeof v !== 'string' || !v.trim() || v.length > 128) continue; return { preset: p, value: v }; }
      if (typeof v !== 'number' || !Number.isFinite(v)) continue;
      if (p.param.scale) v = Math.round(v / p.param.scale);
      if (p.param.int && !Number.isInteger(v)) continue;
      if (!p.param.free && ((p.param.min !== undefined && v < p.param.min) || (p.param.max !== undefined && v > p.param.max))) continue;
      return { preset: p, value: v };
    }
    return null;
  }

  /** Action « Basculer une entité » : mêmes préréglages que « Appeler un service » mais « Basculer »
      toujours en premier (défaut) et jamais de « Personnalisé ». Domaine sans préréglage (inconnu) :
      Basculer via homeassistant.toggle. Domaine sans toggle natif (store, lecteur…) : ses préréglages. */
  const GENERIC_TOGGLE = { id: 'toggle', domain: 'homeassistant', service: 'toggle', svc: null, label: L('Toggle', 'Basculer') };
  function toggleChoices(dom) {
    const list = forDomain(dom).slice();
    if (!list.length) return [GENERIC_TOGGLE];
    const i = list.findIndex((p) => p.id === 'toggle');
    if (i > 0) list.unshift(list.splice(i, 1)[0]);
    return list;
  }

  /** Quelles cartes / champs pour quelle action (fonction pure, testée sans DOM).
      kind : auto | toggle | state | service (toute autre valeur = service, comme avant 1.2.1). */
  const ACTIONS = {
    auto: 'com.novydeck.homeassistant.auto',
    toggle: 'com.novydeck.homeassistant.toggle',
    state: 'com.novydeck.homeassistant.state',
    service: 'com.novydeck.homeassistant.service',
    brightness: 'com.novydeck.homeassistant.brightness',
    color_temp: 'com.novydeck.homeassistant.color_temp',
    cycle: 'com.novydeck.homeassistant.cycle',
    scene: 'com.novydeck.homeassistant.scene',
    scenes_folder: 'com.novydeck.homeassistant.scenes_folder',
  };
  function layout(action) {
    const kind = action === ACTIONS.auto ? 'auto'
      : action === ACTIONS.toggle ? 'toggle'
      : action === ACTIONS.state ? 'state'
      : action === ACTIONS.brightness ? 'brightness'
      : action === ACTIONS.color_temp ? 'color_temp'
      : action === ACTIONS.cycle ? 'cycle'
      : action === ACTIONS.scene ? 'scene'
      : action === ACTIONS.scenes_folder ? 'scenes_folder'
      : 'service';
    const isScene = kind === 'scene' || kind === 'scenes_folder';
    const isBrightness = kind === 'brightness';
    const isColorTemp = kind === 'color_temp';
    const isCycle = kind === 'cycle';
    const isDedicated = isScene || isBrightness || isColorTemp || isCycle;
    return {
      kind,
      autoCard: kind === 'auto',
      serviceCard: kind !== 'auto' && !isDedicated,
      brightnessCard: isBrightness,
      colorTempCard: isColorTemp,
      cycleCard: isCycle,
      sceneCard: isScene,
      entitiesCard: !isDedicated,
      target: kind !== 'auto' && !isDedicated,
      title: kind === 'toggle' ? 'toggleTitle'
        : kind === 'state' ? 'stateTitle'
        : kind === 'brightness' ? 'brightnessTitle'
        : kind === 'color_temp' ? 'tempTitle'
        : kind === 'cycle' ? 'cycleTitle'
        : kind === 'scene' ? 'sceneTitle'
        : kind === 'scenes_folder' ? 'scenesFolderTitle'
        : 'serviceTitle',
      presets: kind === 'toggle' || kind === 'service',
      custom: kind === 'service',
      help: kind === 'service',
      refresh: kind !== 'auto' && !isDedicated,
    };
  }

  const BRIGHTNESS_DIRECTIONS = Object.freeze(['up', 'down']);
  const BRIGHTNESS_MODES = Object.freeze(['keep', 'white']);
  const DEFAULT_WHITE_KELVIN = 4000;
  function lightColorTempInfo(ent) {
    if (!ent || typeof ent !== 'object') {
      return { known: false, supported: false, min: null, max: null, current: null };
    }
    const attrs = ent.attributes && typeof ent.attributes === 'object' ? ent.attributes : null;
    const rawModes = Array.isArray(ent.supported_color_modes) ? ent.supported_color_modes
      : attrs && Array.isArray(attrs.supported_color_modes) ? attrs.supported_color_modes : null;
    const known = Array.isArray(rawModes);
    const supported = known && rawModes.includes('color_temp');
    const posNum = (k) => {
      const v = typeof ent[k] === 'number' ? ent[k]
        : attrs && typeof attrs[k] === 'number' ? attrs[k] : null;
      return v !== null && Number.isFinite(v) && v > 0 ? Math.round(v) : null;
    };
    return {
      known,
      supported,
      min: posNum('min_color_temp_kelvin'),
      max: posNum('max_color_temp_kelvin'),
      current: posNum('color_temp_kelvin'),
    };
  }
  function brightnessPercent(ent, connected = true) {
    if (connected === false) return { available: false, percent: null, reason: 'offline' };
    if (!ent || typeof ent !== 'object' || typeof ent.id !== 'string' || !ent.id.startsWith('light.')) {
      return { available: false, percent: null, reason: 'unknown_entity' };
    }
    const st = typeof ent.state === 'string' ? ent.state.trim().toLowerCase() : '';
    if (!st || st === 'unavailable' || st === 'unknown') {
      return { available: false, percent: null, reason: 'unavailable' };
    }
    if (st === 'off') return { available: true, percent: 0, reason: 'off' };
    const attrs = ent.attributes && typeof ent.attributes === 'object' ? ent.attributes : null;
    const raw = typeof ent.brightness === 'number' ? ent.brightness
      : attrs && typeof attrs.brightness === 'number' ? attrs.brightness : null;
    if (raw !== null && Number.isFinite(raw) && raw >= 0 && raw <= 255) {
      return { available: true, percent: Math.round((raw * 100) / 255), reason: 'ok' };
    }
    const pct = typeof ent.brightness_pct === 'number' ? ent.brightness_pct
      : attrs && typeof attrs.brightness_pct === 'number' ? attrs.brightness_pct : null;
    if (pct !== null && Number.isFinite(pct) && pct >= 0 && pct <= 100) {
      return { available: true, percent: Math.round(pct), reason: 'ok' };
    }
    return { available: false, percent: null, reason: 'no_brightness' };
  }
  function buildBrightnessSettings(prev, entity, direction, mode, kelvin, step) {
    const id = typeof entity === 'string' ? entity.trim() : '';
    if (!/^light\.[a-z0-9_]+$/.test(id)) return null;
    const dir = direction === 'down' ? 'down' : direction === 'up' ? 'up' : null;
    if (!dir) return null;
    const out = { entity: id, direction: dir };
    const rawStep = step === undefined ? (prev && prev.step) : step;
    if (rawStep !== undefined && rawStep !== null && String(rawStep).trim() !== '') {
      const n = Number(rawStep);
      if (!Number.isInteger(n) || n < 1 || n > 25) return null;
      out.step = n;
    }
    if (prev && typeof prev === 'object' && typeof prev.hold === 'boolean') out.hold = prev.hold;
    const resolvedMode = mode === undefined
      ? (prev && typeof prev === 'object' && BRIGHTNESS_MODES.includes(prev.mode) ? prev.mode : 'keep')
      : (BRIGHTNESS_MODES.includes(mode) ? mode : null);
    if (!resolvedMode) return null;
    if (resolvedMode === 'white') {
      out.mode = 'white';
      const rawK = kelvin === undefined
        ? (prev && typeof prev === 'object' ? prev.kelvin : undefined)
        : kelvin;
      if (rawK !== undefined && rawK !== null && String(rawK).trim() !== '') {
        const n = Number(rawK);
        if (!Number.isInteger(n) || n < 1000 || n > 20000) return null;
        out.kelvin = n;
      }
    }
    return out;
  }
  const COLOR_TEMP_DEFAULT_STEP = 100;
  const COLOR_TEMP_MIN_STEP = 50;
  const COLOR_TEMP_MAX_STEP = 1000;
  function buildColorTempSettings(prev, entity, direction, step, hold) {
    const id = typeof entity === 'string' ? entity.trim() : '';
    if (!/^light\.[a-z0-9_]+$/.test(id)) return null;
    const dir = direction === 'down' ? 'down' : direction === 'up' ? 'up' : null;
    if (!dir) return null;
    const rawStep = step === undefined
      ? (prev && typeof prev === 'object' ? prev.step : COLOR_TEMP_DEFAULT_STEP)
      : step;
    let resolvedStep = COLOR_TEMP_DEFAULT_STEP;
    if (rawStep !== undefined && rawStep !== null && String(rawStep).trim() !== '') {
      const n = Number(rawStep);
      if (!Number.isInteger(n) || n < COLOR_TEMP_MIN_STEP || n > COLOR_TEMP_MAX_STEP) return null;
      resolvedStep = n;
    }
    const out = { entity: id, direction: dir, step: resolvedStep };
    const resolvedHold = hold === undefined
      ? !(prev && typeof prev === 'object' && prev.hold === false)
      : Boolean(hold);
    if (resolvedHold === false) out.hold = false;
    if (prev && typeof prev === 'object') {
      if (typeof prev.min_k === 'number' && Number.isInteger(prev.min_k) && prev.min_k > 0) out.min_k = prev.min_k;
      if (typeof prev.max_k === 'number' && Number.isInteger(prev.max_k) && prev.max_k > 0) out.max_k = prev.max_k;
    }
    return out;
  }

  const CYCLE_SOURCES = Object.freeze(['select', 'light_effects', 'scripts_scenes']);
  const CYCLE_MODES = Object.freeze(['next', 'prev', 'random']);
  const CYCLE_MAX_ITEMS = 200;
  function cycleAvailableItems(source, entityId, entities) {
    if (!Array.isArray(entities)) return [];
    if (source === 'select' || source === 'light_effects') {
      const id = typeof entityId === 'string' ? entityId.trim() : '';
      const dom = domainOf(id);
      const domOk = source === 'select' ? (dom === 'select' || dom === 'input_select') : dom === 'light';
      if (!id || !domOk) return [];
      const ent = findEntity(entities, id);
      if (!ent) return [];
      const st = typeof ent.state === 'string' ? ent.state.trim().toLowerCase() : '';
      if (st === 'unavailable') return [];
      const raw = extractStringList(ent, source === 'select' ? 'options' : 'effect_list');
      const seen = new Set();
      const out = [];
      for (const v of raw) {
        if (seen.has(v)) continue;
        seen.add(v);
        out.push({ value: v, label: v });
        if (out.length >= CYCLE_MAX_ITEMS) break;
      }
      return out;
    }
    if (source === 'scripts_scenes') {
      const matched = entities
        .filter((e) => {
          if (!e || typeof e.id !== 'string') return false;
          const dom = domainOf(e.id);
          if (dom !== 'script' && dom !== 'scene') return false;
          const st = typeof e.state === 'string' ? e.state.trim().toLowerCase() : '';
          return st !== 'unavailable';
        })
        .slice()
        .sort((a, b) => a.id.localeCompare(b.id));
      return matched.slice(0, CYCLE_MAX_ITEMS).map((e) => ({
        value: e.id,
        label: typeof e.name === 'string' && e.name ? e.name : e.id,
      }));
    }
    return [];
  }
  function buildCycleSettings(prev, source, entity, items, mode, wrap) {
    if (!CYCLE_SOURCES.includes(source)) return null;
    const resolvedMode = mode === undefined
      ? (prev && typeof prev === 'object' && CYCLE_MODES.includes(prev.mode) ? prev.mode : 'next')
      : (CYCLE_MODES.includes(mode) ? mode : null);
    if (!resolvedMode) return null;
    const resolvedWrap = wrap === undefined
      ? !(prev && typeof prev === 'object' && prev.wrap === false)
      : Boolean(wrap);
    const out = Object.assign({}, prev && typeof prev === 'object' ? prev : {});
    out.source = source;
    out.mode = resolvedMode;
    out.wrap = resolvedWrap;
    if (source === 'select' || source === 'light_effects') {
      const id = typeof entity === 'string' ? entity.trim() : '';
      const re = source === 'select' ? /^(select|input_select)\.[a-z0-9_]+$/ : /^light\.[a-z0-9_]+$/;
      if (!re.test(id)) return null;
      out.entity = id;
    } else {
      delete out.entity;
    }
    if (items === undefined || items === null) {
      delete out.items;
    } else if (Array.isArray(items)) {
      const clean = [];
      const seen = new Set();
      for (const raw of items) {
        if (typeof raw !== 'string' || !raw || raw.length > 128) continue;
        if (source === 'scripts_scenes' && !/^(script|scene)\.[a-z0-9_]+$/.test(raw)) continue;
        if (seen.has(raw)) continue;
        seen.add(raw);
        clean.push(raw);
        if (clean.length >= CYCLE_MAX_ITEMS) break;
      }
      if (!clean.length) return null;
      out.items = clean;
    } else {
      return null;
    }
    return out;
  }

  const SCENE_KINDS = Object.freeze(['light_effect', 'select_option', 'scene']);
  const FOLDER_FAVORITES_MODES = Object.freeze(['all', 'favorites_first', 'favorites_only']);
  const FOLDER_MAX_ITEMS = 200;
  const FOLDER_DEFAULT_PAGE_SIZE = 12;

  function applyFolderFavorites(items, favorites, mode) {
    const list = Array.isArray(items) ? items : [];
    const favs = [];
    const seenFav = new Set();
    if (Array.isArray(favorites)) {
      for (const raw of favorites) {
        if (typeof raw !== 'string' || !raw || raw.length > 128) continue;
        if (seenFav.has(raw)) continue;
        seenFav.add(raw);
        favs.push(raw);
        if (favs.length >= FOLDER_MAX_ITEMS) break;
      }
    }
    const resolvedMode = FOLDER_FAVORITES_MODES.includes(mode)
      ? mode
      : (favs.length > 0 ? 'favorites_only' : 'all');
    let out = list;
    if (resolvedMode === 'favorites_only') {
      out = [];
      for (const fav of favs) {
        const match = list.find((it) => it && it.value === fav);
        if (match) out.push(match);
      }
    } else if (resolvedMode === 'favorites_first') {
      out = [];
      const used = new Set();
      for (const fav of favs) {
        const idx = list.findIndex((it) => it && it.value === fav);
        if (idx >= 0 && !used.has(idx)) {
          used.add(idx);
          out.push(list[idx]);
        }
      }
      for (let i = 0; i < list.length; i += 1) {
        if (!used.has(i)) out.push(list[i]);
      }
    }
    return out.map((it, idx) => Object.assign({}, it, { id: String(idx) }));
  }

  function isEntityAvailable(ent, connected = true) {
    if (connected === false || !ent || typeof ent !== 'object') return false;
    if (typeof ent.id !== 'string' || !ent.id.includes('.')) return false;
    if (typeof ent.state !== 'string') return false;
    const st = ent.state.trim().toLowerCase();
    return st.length > 0 && st !== 'unavailable' && st !== 'unknown';
  }

  function findEntity(entities, id) {
    if (!Array.isArray(entities) || typeof id !== 'string' || !id) return null;
    return entities.find((e) => e && e.id === id) || null;
  }

  function extractStringList(ent, key) {
    const raw = Array.isArray(ent[key])
      ? ent[key]
      : (ent.attributes && Array.isArray(ent.attributes[key]) ? ent.attributes[key] : []);
    const out = [];
    for (const v of raw) {
      if (typeof v === 'string' && v.length > 0 && v.length <= 128) out.push(v);
    }
    return out;
  }

  function clampMaxItems(options) {
    const req = options && Number.isInteger(options.maxItems) && options.maxItems > 0 ? options.maxItems : FOLDER_MAX_ITEMS;
    return Math.min(req, FOLDER_MAX_ITEMS);
  }

  /** Filtre les entités scene.* par préfixe littéral non vide (aucune regex). */
  function listScenesByPrefix(entities, prefix, options) {
    if (!Array.isArray(entities) || typeof prefix !== 'string') return [];
    const raw = prefix.trim();
    if (!raw) return [];
    const full = raw.startsWith('scene.') ? raw : `scene.${raw}`;
    if (full.length <= 'scene.'.length) return [];
    const max = options && options.maxItems === Infinity ? Infinity : clampMaxItems(options);
    const out = [];
    for (const e of entities) {
      if (!e || typeof e.id !== 'string') continue;
      if (domainOf(e.id) !== 'scene') continue;
      if (e.id.startsWith(full)) {
        out.push(e);
        if (out.length >= max) break;
      }
    }
    return out;
  }

  /** Résout une source de scènes/effets/options sans écriture si hors ligne/inconnu/indisponible. */
  function resolveSceneSource(source, entities, options) {
    const fail = (reason) => ({ ok: false, writable: false, reason, items: [], total: 0, truncated: false });
    const connected = !(options && options.connected === false);
    if (!connected) return fail('offline');
    if (!source || typeof source !== 'object') return fail('invalid_source');
    const kind = source.kind;
    const max = clampMaxItems(options);

    if (kind === 'light_effect' || kind === 'select_option') {
      const id = typeof source.entity === 'string' ? source.entity.trim() : '';
      const dom = domainOf(id);
      const validDom = kind === 'light_effect' ? dom === 'light' : (dom === 'select' || dom === 'input_select');
      if (!id || !validDom) return fail('invalid_domain');
      const ent = findEntity(entities, id);
      if (!ent) return fail('unknown_entity');
      if (!isEntityAvailable(ent, true)) return fail('unavailable');
      const values = extractStringList(ent, kind === 'light_effect' ? 'effect_list' : 'options');
      const curEffect = typeof ent.effect === 'string' ? ent.effect : (ent.attributes && typeof ent.attributes.effect === 'string' ? ent.attributes.effect : null);
      const allItems = values.map((val, idx) => ({
        id: String(idx),
        label: val,
        value: val,
        entity: ent.id,
        kind,
        active: kind === 'select_option' ? val === ent.state : (ent.state.trim().toLowerCase() === 'on' && curEffect === val),
      }));
      const hasFav = Array.isArray(source.favorites) || typeof source.favorites_mode === 'string';
      const ordered = hasFav ? applyFolderFavorites(allItems, source.favorites, source.favorites_mode) : allItems;
      const sliced = ordered.slice(0, max).map((it, idx) => Object.assign({}, it, { id: String(idx) }));
      return { ok: true, writable: true, kind, entity: ent.id, items: sliced, total: ordered.length, truncated: ordered.length > max };
    }

    if (kind === 'scene') {
      let matched = [];
      if (Array.isArray(source.entities) && source.entities.length > 0) {
        for (const rawId of source.entities) {
          if (typeof rawId !== 'string' || domainOf(rawId) !== 'scene') continue;
          const ent = findEntity(entities, rawId);
          if (ent && isEntityAvailable(ent, true)) matched.push(ent);
        }
        if (!matched.length) return fail('unavailable');
      } else if (typeof source.entity === 'string' && source.entity.trim()) {
        const id = source.entity.trim();
        if (domainOf(id) !== 'scene') return fail('invalid_domain');
        const ent = findEntity(entities, id);
        if (!ent) return fail('unknown_entity');
        if (!isEntityAvailable(ent, true)) return fail('unavailable');
        matched = [ent];
      } else if (typeof source.prefix === 'string') {
        const raw = source.prefix.trim();
        if (!raw || raw === 'scene.') return fail('invalid_prefix');
        matched = listScenesByPrefix(entities, raw, { maxItems: Infinity }).filter((e) => isEntityAvailable(e, true));
      } else {
        return fail('missing_source');
      }
      const allItems = matched.map((e, idx) => ({
        id: String(idx),
        label: typeof e.name === 'string' && e.name ? e.name : e.id,
        value: e.id,
        entity: e.id,
        kind: 'scene',
        active: false,
      }));
      const hasFav = Array.isArray(source.favorites) || typeof source.favorites_mode === 'string';
      const ordered = hasFav ? applyFolderFavorites(allItems, source.favorites, source.favorites_mode) : allItems;
      const sliced = ordered.slice(0, max).map((it, idx) => Object.assign({}, it, { id: String(idx) }));
      return { ok: true, writable: true, kind: 'scene', items: sliced, total: ordered.length, truncated: ordered.length > max };
    }

    return fail('invalid_kind');
  }

  /** Construit la commande HA d'une scène/effet/option ; refuse toute écriture si hors ligne/inconnu/indisponible. */
  function buildSceneCommand(selection, entities, options) {
    const fail = (reason) => ({ ok: false, writable: false, reason, command: null });
    const connected = !(options && options.connected === false);
    if (!connected) return fail('offline');
    if (!selection || typeof selection !== 'object') return fail('invalid_selection');
    const id = typeof selection.entity === 'string' ? selection.entity.trim() : '';
    const ent = findEntity(entities, id);
    if (!ent) return fail('unknown_entity');
    if (!isEntityAvailable(ent, true)) return fail('unavailable');
    const dom = domainOf(ent.id);

    if (selection.kind === 'light_effect') {
      if (dom !== 'light') return fail('invalid_domain');
      if (typeof selection.effect !== 'string' || !selection.effect || selection.effect.length > 128) return fail('invalid_effect');
      return { ok: true, writable: true, command: { domain: 'light', service: 'turn_on', data: { entity_id: ent.id, effect: selection.effect } } };
    }
    if (selection.kind === 'select_option') {
      if (dom !== 'select' && dom !== 'input_select') return fail('invalid_domain');
      if (typeof selection.option !== 'string' || !selection.option || selection.option.length > 128) return fail('invalid_option');
      return { ok: true, writable: true, command: { domain: dom, service: 'select_option', data: { entity_id: ent.id, option: selection.option } } };
    }
    if (selection.kind === 'scene') {
      if (dom !== 'scene') return fail('invalid_domain');
      return { ok: true, writable: true, command: { domain: 'scene', service: 'turn_on', data: { entity_id: ent.id } } };
    }
    return fail('invalid_kind');
  }

  /** Pagination déterministe (sans perte ni déduplication) pour listes > 15 éléments. */
  function paginateItems(items, page = 0, pageSize = FOLDER_DEFAULT_PAGE_SIZE) {
    const list = Array.isArray(items) ? items : [];
    const size = Number.isInteger(pageSize) && pageSize > 0 ? pageSize : FOLDER_DEFAULT_PAGE_SIZE;
    const total = list.length;
    const pageCount = Math.max(1, Math.ceil(total / size));
    const cur = Number.isInteger(page) ? Math.min(Math.max(0, page), pageCount - 1) : 0;
    return {
      page: cur,
      pageCount,
      pageSize: size,
      total,
      hasPrev: cur > 0,
      hasNext: cur < pageCount - 1,
      items: list.slice(cur * size, (cur + 1) * size),
    };
  }

  /** Détecte les entités de segments LED (ex. light.g2m_ecran_pc_segment_11 ou « Segment 11 ») à masquer dans l'inspecteur. */
  function isSegmentEntity(entity) {
    if (!entity || typeof entity !== 'object') return false;
    const id = typeof entity.id === 'string' ? entity.id.toLowerCase() : '';
    const name = typeof entity.name === 'string' ? entity.name : '';
    if (id.includes('_segment_')) return true;
    if (/\bsegment\s+\d+\b/i.test(name)) return true;
    return false;
  }

  function rawStringList(entity, key) {
    if (!entity || typeof entity !== 'object') return [];
    const raw = Array.isArray(entity[key])
      ? entity[key]
      : (entity.attributes && Array.isArray(entity.attributes[key]) ? entity.attributes[key] : []);
    const out = [];
    const seen = new Set();
    for (const v of raw) {
      if (typeof v !== 'string' || !v || v.length > 128 || seen.has(v)) continue;
      seen.add(v);
      out.push(v);
    }
    return out;
  }

  /** Retrouve les sélecteurs (select.* du même appareil et input_select.* associés) d'une lumière. */
  function lightDeviceSelectors(lightEntity, entities) {
    const list = Array.isArray(entities) ? entities : [];
    if (!lightEntity || domainOf(lightEntity.id) !== 'light') {
      return { linkedInputSelects: [], sameDeviceSelects: [] };
    }
    const devId = typeof lightEntity.device_id === 'string' && lightEntity.device_id.trim() ? lightEntity.device_id.trim() : '';
    const dot = lightEntity.id.indexOf('.');
    const lightSlug = dot >= 0 ? lightEntity.id.slice(dot + 1).toLowerCase() : '';
    const stopTokens = new Set(['light', 'led', 'lamp', 'lampe', 'lumiere', 'mode', 'scene', 'g2m']);
    const lightTokens = lightSlug.split('_').filter((t) => t.length >= 4 && !stopTokens.has(t));

    const sameDeviceSelects = list.filter((e) => {
      if (!e || domainOf(e.id) !== 'select') return false;
      if (!isEntityAvailable(e, true)) return false;
      if (!rawStringList(e, 'options').length) return false;
      if (devId && typeof e.device_id === 'string' && e.device_id.trim() === devId) return true;
      if (!devId && lightSlug) {
        const sDot = e.id.indexOf('.');
        const sSlug = sDot >= 0 ? e.id.slice(sDot + 1).toLowerCase() : '';
        if (sSlug.startsWith(lightSlug + '_')) return true;
      }
      return false;
    }).sort((a, b) => {
      const aScene = a.id.toLowerCase().includes('scene') ? 0 : 1;
      const bScene = b.id.toLowerCase().includes('scene') ? 0 : 1;
      if (aScene !== bScene) return aScene - bScene;
      return a.id.localeCompare(b.id);
    });

    const deviceOpts = new Set();
    for (const s of sameDeviceSelects) {
      for (const o of rawStringList(s, 'options')) deviceOpts.add(o);
    }

    const linkedInputSelects = list.filter((e) => {
      if (!e || domainOf(e.id) !== 'input_select') return false;
      if (!isEntityAvailable(e, true)) return false;
      const opts = rawStringList(e, 'options');
      if (!opts.length) return false;
      const sDot = e.id.indexOf('.');
      const slug = sDot >= 0 ? e.id.slice(sDot + 1).toLowerCase() : '';
      const slugTokens = new Set(slug.split('_').filter((t) => t.length >= 4));
      const exactSlugMatch = !!lightSlug && (slug === 'mode_' + lightSlug || slug === lightSlug + '_mode' || slug === lightSlug + '_scene' || slug.endsWith('_' + lightSlug));
      const tokenMatch = lightTokens.some((t) => slugTokens.has(t));
      if (!exactSlugMatch && !tokenMatch) return false;
      if (exactSlugMatch) return true;
      if (deviceOpts.size > 0) {
        let overlap = 0;
        for (const o of opts) {
          if (deviceOpts.has(o)) overlap++;
          if (overlap >= 3) return true;
        }
      }
      return false;
    }).sort((a, b) => a.id.localeCompare(b.id));

    return { linkedInputSelects, sameDeviceSelects };
  }

  /** Liste fusionnée des scènes/effets d'une lumière et de son appareil, avec cible (kind, entity) par choix. */
  function lightDeviceScenes(lightEntity, entities) {
    if (!lightEntity || domainOf(lightEntity.id) !== 'light') return [];
    const { linkedInputSelects, sameDeviceSelects } = lightDeviceSelectors(lightEntity, entities);
    const out = [];
    const seen = new Set();
    const add = (value, kind, entity) => {
      if (seen.has(value)) return;
      seen.add(value);
      out.push({ value, kind, entity });
    };
    for (const sel of linkedInputSelects) {
      for (const o of rawStringList(sel, 'options')) add(o, 'select_option', sel.id);
    }
    for (const ef of rawStringList(lightEntity, 'effect_list')) {
      add(ef, 'light_effect', lightEntity.id);
    }
    for (const sel of sameDeviceSelects) {
      for (const o of rawStringList(sel, 'options')) add(o, 'select_option', sel.id);
    }
    return out;
  }

  /** Détermine la cible principale (select/input_select ou light) pour dossier/cycle à partir d'une lumière. */
  function primaryLightSceneTarget(lightEntity, entities) {
    if (!lightEntity || domainOf(lightEntity.id) !== 'light') return null;
    const { linkedInputSelects, sameDeviceSelects } = lightDeviceSelectors(lightEntity, entities);
    const lightEffects = rawStringList(lightEntity, 'effect_list');
    if (linkedInputSelects.length && rawStringList(linkedInputSelects[0], 'options').length > lightEffects.length) {
      return { kind: 'select_option', cycleSource: 'select', entity: linkedInputSelects[0].id };
    }
    if (sameDeviceSelects.length && rawStringList(sameDeviceSelects[0], 'options').length > lightEffects.length) {
      return { kind: 'select_option', cycleSource: 'select', entity: sameDeviceSelects[0].id };
    }
    return { kind: 'light_effect', cycleSource: 'light_effects', entity: lightEntity.id };
  }

  const api = {
    TABLE, CUSTOM, GROUP, ACTIONS, GENERIC_TOGGLE, BRIGHTNESS_DIRECTIONS, BRIGHTNESS_MODES, DEFAULT_WHITE_KELVIN, COLOR_TEMP_DEFAULT_STEP, COLOR_TEMP_MIN_STEP, COLOR_TEMP_MAX_STEP, CYCLE_SOURCES, CYCLE_MODES, CYCLE_MAX_ITEMS, SCENE_KINDS, FOLDER_FAVORITES_MODES, FOLDER_MAX_ITEMS, FOLDER_DEFAULT_PAGE_SIZE,
    domainOf, forDomain, byId, first, serviceDomain, isEmpty, label, validate, build, match, toggleChoices, layout,
    brightnessPercent, lightColorTempInfo, buildBrightnessSettings, buildColorTempSettings, cycleAvailableItems, buildCycleSettings,
    isEntityAvailable, isSegmentEntity, lightDeviceSelectors, lightDeviceScenes, primaryLightSceneTarget, listScenesByPrefix, applyFolderFavorites, resolveSceneSource, buildSceneCommand, paginateItems,
  };
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.HAPresets = api;
})(typeof self !== 'undefined' ? self : this);
